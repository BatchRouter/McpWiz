use std::collections::BTreeMap;
use std::ffi::OsString;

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
    /// Compare contents when checking whether files can be skipped. Defaults to true.
    #[serde(default = "verify_by_default")]
    verify: bool,
}

#[derive(Deserialize, JsonSchema, Serialize)]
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
        "Compare two existing, separate workspace directories and report the changes an additive CopyWiz sync would make. This preview leaves both directories intact.",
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

    let mut args: Vec<OsString> = vec!["sync".into(), "--dry-run".into(), "--json".into()];
    if verify {
        args.push("--verify".into());
    }
    args.extend([
        "--".into(),
        source.as_os_str().to_owned(),
        destination.as_os_str().to_owned(),
    ]);
    let response = runtime.run(Backend::Copy, &args, cancel).await?;
    let plan: SyncPlan = backend_json("CopyWiz", &response.stdout)?;
    if !plan.dry_run
        || !plan.plan_complete
        || plan.files_copied != 0
        || plan.dirs_created != 0
        || plan.errors_total != 0
    {
        return Err("CopyWiz did not report a complete dry-run plan".to_owned());
    }
    output(SyncPreview {
        source: workspace_path(runtime, &source)?,
        destination: workspace_path(runtime, &destination)?,
        plan,
    })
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
