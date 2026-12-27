use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::runtime::{Backend, Runtime};

use super::{
    StagedOutput, backend_json, input, output, read_tree, require_directory,
    require_outside_source, workspace_path,
};

pub(super) const NAME: &str = "copywiz_copy";
pub(super) const PREVIEW: &str = "copywiz_sync_preview";
const PREVIEW_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_PREVIEW_ENTRIES: usize = 100_000;
const MAX_COMPARED_BYTES: u64 = 512 * 1024 * 1024;
const COMPARE_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CopyInput {
    /// Workspace-relative file or directory to copy.
    source: String,
    /// New workspace-relative path. Its parent directory must exist.
    destination: String,
    /// Verify copied file contents with BLAKE3.
    #[serde(default = "verify_by_default")]
    verify: bool,
}

fn verify_by_default() -> bool {
    true
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SyncPreviewInput {
    /// Existing workspace-relative directory whose contents would be copied.
    source: String,
    /// Existing, separate workspace-relative directory to compare with the source.
    destination: String,
    /// Compare up to 512 MiB of file contents. Defaults to true. Uncertain equality is counted as an update.
    #[serde(default = "verify_by_default")]
    verify: bool,
}

#[derive(Debug, JsonSchema, Serialize)]
struct SyncPlan {
    dry_run: bool,
    plan_complete: bool,
    files_total: u64,
    files_unchanged: u64,
    files_to_copy: u64,
    files_to_update: u64,
    dirs_to_create: u64,
    files_copied: u64,
    dirs_created: u64,
    skipped: u64,
    errors_total: u64,
}

#[derive(JsonSchema, Serialize)]
struct SyncPreview {
    source: String,
    destination: String,
    preview_source: &'static str,
    plan: SyncPlan,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct CopySummary {
    files_copied: u64,
    bytes_copied: u64,
    files_failed: u64,
    verified_files: u64,
    verify_mismatches: u64,
    symlinks_created: u64,
    errors_total: u64,
    #[serde(flatten)]
    details: BTreeMap<String, Value>,
}

#[derive(JsonSchema, Serialize)]
struct CopyResult {
    source: String,
    destination: String,
    verified: bool,
    summary: CopySummary,
}

pub(super) fn tool() -> Tool {
    super::tool::<CopyInput, CopyResult>(
        NAME,
        "Copy files or directories",
        "Use CopyWiz to copy a workspace file or directory to a new path. Content verification defaults to on. The tool rejects symbolic links and special files.",
        false,
    )
}

pub(super) fn preview_tool() -> Tool {
    super::tool::<SyncPreviewInput, SyncPreview>(
        PREVIEW,
        "Preview directory sync",
        "Compare two separate workspace directories and estimate an additive sync without changing either directory. McpWiz plans locally and counts uncertain equality as an update. Destination-only files remain in place.",
        true,
    )
}

pub(super) async fn preview(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let SyncPreviewInput {
        source,
        destination,
        verify,
    } = input(arguments)?;
    let _write = runtime.write_lock().lock().await;
    let source = read_tree(runtime, source, &cancel).await?;
    let destination = read_tree(runtime, destination, &cancel).await?;
    require_directory(&source)?;
    require_directory(&destination)?;
    if same_file::is_same_file(&source, &destination)
        .map_err(|error| format!("Could not compare the sync directories: {error}"))?
    {
        return Err("Choose separate directories for a sync preview".to_owned());
    }
    require_outside_source(runtime.root(), &source, &destination)?;
    require_outside_source(runtime.root(), &destination, &source)?;

    let relative_source = workspace_path(runtime, &source)?;
    let relative_destination = workspace_path(runtime, &destination)?;
    let runtime = runtime.clone();
    let plan = tokio::task::spawn_blocking(move || {
        compare_directories(&runtime, &source, &destination, verify, &cancel)
    })
    .await
    .map_err(|_| "Could not finish comparing the sync directories".to_owned())??;
    output(SyncPreview {
        source: relative_source,
        destination: relative_destination,
        preview_source: "mcpwiz",
        plan,
    })
}

struct CompareBudget<'a> {
    cancel: &'a CancellationToken,
    deadline: Instant,
    remaining: u64,
}

impl CompareBudget<'_> {
    fn check(&self) -> Result<(), String> {
        if self.cancel.is_cancelled() {
            return Err("Tool call cancelled.".to_owned());
        }
        if Instant::now() >= self.deadline {
            return Err("Directory comparison exceeded the 10 second limit.".to_owned());
        }
        Ok(())
    }
}

fn compare_directories(
    runtime: &Runtime,
    source: &Path,
    destination: &Path,
    verify: bool,
    cancel: &CancellationToken,
) -> Result<SyncPlan, String> {
    let source_relative = workspace_path(runtime, source)?;
    let destination_relative = workspace_path(runtime, destination)?;
    require_directory(&runtime.read_path(&source_relative)?)?;
    require_directory(&runtime.read_path(&destination_relative)?)?;
    let mut plan = SyncPlan {
        dry_run: true,
        plan_complete: true,
        files_total: 0,
        files_unchanged: 0,
        files_to_copy: 0,
        files_to_update: 0,
        dirs_to_create: 0,
        files_copied: 0,
        dirs_created: 0,
        skipped: 0,
        errors_total: 0,
    };
    let mut budget = CompareBudget {
        cancel,
        deadline: Instant::now() + PREVIEW_TIMEOUT,
        remaining: MAX_COMPARED_BYTES,
    };
    let mut stack = vec![(directory_entries(source)?, Some(destination.to_path_buf()))];
    let mut entries = 0;
    let mut buffers = vec![[0u8; COMPARE_CHUNK_BYTES]; 2];
    while let Some((directory, target_directory)) = stack.last_mut() {
        budget.check()?;
        let Some(entry) = directory.next() else {
            stack.pop();
            continue;
        };
        entries += 1;
        if entries > MAX_PREVIEW_ENTRIES {
            return Err("Directory comparison exceeds the 100,000 entry limit.".to_owned());
        }
        let entry = entry.map_err(|error| format!("Cannot read a source entry: {error}"))?;
        let source_path = entry.path();
        let source_relative = workspace_path(runtime, &source_path)?;
        let source_metadata = current_metadata(runtime, &source_path, &source_relative)?;
        let target_path = target_directory
            .as_ref()
            .map(|dir| dir.join(entry.file_name()));
        let target = target_path
            .map(|path| compare_target(runtime, path))
            .transpose()?
            .flatten();
        if let Some((_, _, metadata)) = &target
            && metadata.is_dir() != source_metadata.is_dir()
        {
            return Err(format!(
                "The destination has a conflicting file type for {source_relative:?}"
            ));
        }
        if source_metadata.is_dir() {
            let target_dir = target.map(|(path, _, _)| path);
            plan.dirs_to_create += u64::from(target_dir.is_none());
            stack.push((directory_entries(&source_path)?, target_dir));
        } else {
            plan.files_total += 1;
            match target {
                None => plan.files_to_copy += 1,
                Some((path, relative, metadata)) => {
                    if verify
                        && compare_files(
                            runtime,
                            (&source_path, &source_relative, &source_metadata),
                            (&path, &relative, &metadata),
                            &mut budget,
                            &mut buffers,
                        )?
                    {
                        plan.files_unchanged += 1;
                    } else {
                        plan.files_to_update += 1;
                    }
                }
            }
        }
    }
    Ok(plan)
}

fn directory_entries(path: &Path) -> Result<fs::ReadDir, String> {
    fs::read_dir(path).map_err(|error| format!("Cannot read a preview directory: {error}"))
}

fn current_metadata(
    runtime: &Runtime,
    absolute: &Path,
    relative: &str,
) -> Result<Metadata, String> {
    if runtime.read_path(relative)? != absolute {
        return Err("A path changed during the directory comparison.".to_owned());
    }
    let metadata = fs::symlink_metadata(absolute)
        .map_err(|error| format!("Cannot inspect preview entry: {error}"))?;
    if !metadata.is_file() && !metadata.is_dir() {
        return Err("A file type changed during the directory comparison.".to_owned());
    }
    Ok(metadata)
}

fn compare_target(
    runtime: &Runtime,
    path: PathBuf,
) -> Result<Option<(PathBuf, String, Metadata)>, String> {
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Cannot inspect destination entry: {error}")),
        Ok(_) => {
            let relative = workspace_path(runtime, &path)?;
            let metadata = current_metadata(runtime, &path, &relative)?;
            Ok(Some((path, relative, metadata)))
        }
    }
}

fn compare_files(
    runtime: &Runtime,
    left: (&Path, &str, &Metadata),
    right: (&Path, &str, &Metadata),
    budget: &mut CompareBudget<'_>,
    buffers: &mut [[u8; COMPARE_CHUNK_BYTES]],
) -> Result<bool, String> {
    let size = left.2.len();
    if size != right.2.len() || size > budget.remaining / 2 {
        return Ok(false);
    }
    let (Ok(mut left_file), Ok(mut right_file)) =
        (open_preview_file(left.0), open_preview_file(right.0))
    else {
        return Ok(false);
    };
    if !unchanged_handle(&left_file, left.2) || !unchanged_handle(&right_file, right.2) {
        return Ok(false);
    }
    let [left_buf, right_buf] = buffers else {
        unreachable!("comparison uses two buffers")
    };
    let mut unread = size;
    while unread > 0 {
        budget.check()?;
        let chunk = unread.min(COMPARE_CHUNK_BYTES as u64) as usize;
        budget.remaining -= (chunk * 2) as u64;
        if left_file.read_exact(&mut left_buf[..chunk]).is_err()
            || right_file.read_exact(&mut right_buf[..chunk]).is_err()
            || left_buf[..chunk] != right_buf[..chunk]
        {
            return Ok(false);
        }
        unread -= chunk as u64;
    }
    Ok(still_current(runtime, left, left_file)? && still_current(runtime, right, right_file)?)
}

fn open_preview_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(path)
}

fn unchanged_handle(file: &File, original: &Metadata) -> bool {
    let Ok(metadata) = file.metadata() else {
        return false;
    };
    if !metadata.is_file() || metadata.len() != original.len() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    original
        .modified()
        .ok()
        .is_some_and(|modified| metadata.modified().ok() == Some(modified))
}

fn still_current(
    runtime: &Runtime,
    entry: (&Path, &str, &Metadata),
    file: File,
) -> Result<bool, String> {
    let current = current_metadata(runtime, entry.0, entry.1)?;
    if !unchanged_handle(&file, entry.2) || !unchanged_handle(&file, &current) {
        return Ok(false);
    }
    Ok(matches!(
        (same_file::Handle::from_file(file), same_file::Handle::from_path(entry.0)),
        (Ok(before), Ok(after)) if before == after
    ))
}

pub(super) async fn copy(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let CopyInput {
        source,
        destination,
        verify,
    } = input(arguments)?;
    let _write = runtime.write_lock().lock().await;
    let target = runtime.new_path(&destination)?;
    let source = read_tree(runtime, source, &cancel).await?;
    require_outside_source(runtime.root(), &source, &target)?;

    let relative_source = workspace_path(runtime, &source)?;
    let relative_destination = workspace_path(runtime, &target)?;
    let stage = StagedOutput::new(&target)?;
    if source.is_dir() {
        stage.require_folder_publication()?;
    }
    let mut args: Vec<OsString> = vec!["copy".into(), "--json".into()];
    if verify {
        args.push("--verify".into());
    }
    // CopyWiz v0.3.0 has no -- separator. The validated absolute paths
    // cannot be interpreted as any of its options.
    args.extend([source.into_os_string(), stage.path.clone().into_os_string()]);
    let result = runtime.run(Backend::Copy, &args, cancel.clone()).await?;
    let summary: CopySummary = backend_json("CopyWiz", &result.stdout)?;
    if summary.files_failed != 0 || summary.verify_mismatches != 0 || summary.errors_total != 0 {
        return Err("CopyWiz reported copy or verification errors".to_owned());
    }
    if summary.symlinks_created != 0 {
        return Err("CopyWiz encountered a symbolic link while copying the source".to_owned());
    }
    read_tree(runtime, workspace_path(runtime, &stage.path)?, &cancel).await?;
    stage.publish(runtime, &destination, &target, &cancel)?;

    output(CopyResult {
        source: relative_source,
        destination: relative_destination,
        verified: verify,
        summary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Runtime, PathBuf, PathBuf) {
        let workspace = tempfile::tempdir().unwrap();
        let runtime = Runtime::new(
            workspace.path(),
            false,
            crate::runtime::Backends::default(),
            Duration::from_secs(2),
            100,
        )
        .unwrap();
        let source = runtime.root().join("source");
        let destination = runtime.root().join("destination");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&destination).unwrap();
        (workspace, runtime, source, destination)
    }

    #[test]
    fn preview_counts_moves_as_additive_changes_without_writing() {
        let (_workspace, runtime, source, destination) = setup();
        fs::create_dir(source.join("sub")).unwrap();
        fs::write(source.join("sub/new"), b"new").unwrap();
        fs::write(source.join("same"), b"alpha").unwrap();
        fs::write(source.join("update"), b"alpha").unwrap();
        fs::write(destination.join("same"), b"alpha").unwrap();
        fs::write(destination.join("update"), b"delta").unwrap();
        fs::write(destination.join("keep"), b"xyz").unwrap();
        let plan = compare_directories(
            &runtime,
            &source,
            &destination,
            true,
            &CancellationToken::new(),
        )
        .unwrap();
        assert!(plan.dry_run);
        assert!(plan.plan_complete);
        assert_eq!(plan.files_total, 3);
        assert_eq!(plan.files_to_copy, 1);
        assert_eq!(plan.files_to_update, 1);
        assert_eq!(plan.files_unchanged, 1);
        assert_eq!(plan.dirs_to_create, 1);
        assert_eq!(plan.files_copied, 0);
        assert_eq!(fs::read(destination.join("update")).unwrap(), b"delta");
        assert_eq!(fs::read(destination.join("keep")).unwrap(), b"xyz");
        assert!(!destination.join("sub").exists());
        let plan = compare_directories(
            &runtime,
            &source,
            &destination,
            false,
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(plan.files_unchanged, 0);
        assert_eq!(plan.files_to_update, 2);
    }

    #[test]
    fn preview_reports_kind_conflicts_and_honors_cancellation() {
        let (_workspace, runtime, source, destination) = setup();
        fs::write(source.join("conflict"), b"file").unwrap();
        fs::create_dir(destination.join("conflict")).unwrap();
        assert!(
            compare_directories(
                &runtime,
                &source,
                &destination,
                true,
                &CancellationToken::new()
            )
            .unwrap_err()
            .contains("conflicting file type")
        );
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(
            compare_directories(&runtime, &source, &destination, true, &cancelled)
                .unwrap_err()
                .contains("cancelled")
        );
    }
}
