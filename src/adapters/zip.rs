use std::ffi::OsString;
use std::path::{Path, PathBuf};

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::runtime::{Backend, Runtime};

use super::{
    StagedOutput, backend_json, input, output, read_tree, require_outside_source, workspace_path,
};

pub(super) const LIST: &str = "zipwiz_list";
pub(super) const TEST: &str = "zipwiz_test";
pub(super) const CREATE: &str = "zipwiz_create";
pub(super) const EXTRACT: &str = "zipwiz_extract";
const MAX_INPUTS: usize = 64;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ArchiveInput {
    /// Existing workspace-relative archive file in a built-in ZipWiz format.
    archive: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateInput {
    /// New workspace-relative archive path. The file extension selects a built-in format.
    archive: String,
    /// Workspace-relative files and directories to add.
    #[schemars(length(min = 1, max = 64))]
    inputs: Vec<String>,
    /// ZipWiz compression preset. Defaults to standard.
    #[serde(default)]
    preset: Preset,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Preset {
    Quick,
    #[default]
    Standard,
    Maximum,
}

impl Preset {
    fn as_arg(&self) -> &'static str {
        match self {
            Self::Quick => "quick",
            Self::Standard => "standard",
            Self::Maximum => "maximum",
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExtractInput {
    /// Existing workspace-relative archive file in a built-in ZipWiz format.
    archive: String,
    /// New workspace-relative directory. Its parent directory must exist.
    destination: String,
}

#[derive(Deserialize)]
struct Receipt {
    action: String,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Entry {
    name: String,
    size: u64,
    is_dir: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    modified_unix_seconds: Option<i64>,
}

#[derive(JsonSchema, Serialize)]
struct ArchiveList {
    archive: String,
    entries: Vec<Entry>,
}

#[derive(JsonSchema, Serialize)]
struct ArchiveTest {
    archive: String,
    verified: bool,
}

#[derive(JsonSchema, Serialize)]
struct Created {
    archive: String,
    created: bool,
}

#[derive(JsonSchema, Serialize)]
struct Extracted {
    archive: String,
    destination: String,
    extracted: bool,
}

pub(super) fn list_tool() -> Tool {
    super::tool::<ArchiveInput, ArchiveList>(
        LIST,
        "List archive members",
        "Read file and directory names, sizes, and available timestamps in an unencrypted archive using a built-in ZipWiz format.",
        true,
    )
}

pub(super) fn test_tool() -> Tool {
    super::tool::<ArchiveInput, ArchiveTest>(
        TEST,
        "Verify archive integrity",
        "Use ZipWiz to verify the integrity and member names of an unencrypted archive in a built-in format.",
        true,
    )
}

pub(super) fn create_tool() -> Tool {
    super::tool::<CreateInput, Created>(
        CREATE,
        "Create an archive",
        "Create and verify an unencrypted archive from workspace files and directories. Use a new destination filename with a built-in ZipWiz extension such as .zwz, .zip, .7z, or .tar.gz.",
        false,
    )
}

pub(super) fn extract_tool() -> Tool {
    super::tool::<ExtractInput, Extracted>(
        EXTRACT,
        "Extract an archive",
        "Use ZipWiz to extract an unencrypted archive in a built-in format into a new workspace directory. The destination appears only after successful extraction.",
        false,
    )
}

pub(super) async fn list(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let ArchiveInput { archive } = input(arguments)?;
    let path = archive_path(runtime, &archive)?;
    let entries = run(runtime, "list", &[], &[&path], cancel).await?;
    output(ArchiveList {
        archive: workspace_path(runtime, &path)?,
        entries,
    })
}

pub(super) async fn test(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let ArchiveInput { archive } = input(arguments)?;
    let path = archive_path(runtime, &archive)?;
    confirm(
        run(runtime, "test", &[], &[&path], cancel).await?,
        "verified",
    )?;
    output(ArchiveTest {
        archive: workspace_path(runtime, &path)?,
        verified: true,
    })
}

pub(super) async fn create(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let CreateInput {
        archive,
        inputs,
        preset,
    } = input(arguments)?;
    if !(1..=MAX_INPUTS).contains(&inputs.len()) {
        return Err(format!(
            "inputs must contain from 1 through {MAX_INPUTS} paths"
        ));
    }

    let _write = runtime.write_lock().lock().await;
    let target = runtime.new_path(&archive)?;
    let relative = workspace_path(runtime, &target)?;
    let mut sources = Vec::with_capacity(inputs.len());
    for path in inputs {
        let source = read_tree(runtime, path, &cancel).await?;
        require_outside_source(runtime.root(), &source, &target)?;
        sources.push(source);
    }
    let stage = StagedOutput::new(&target)?;
    let paths = std::iter::once(stage.path.as_path())
        .chain(sources.iter().map(PathBuf::as_path))
        .collect::<Vec<_>>();
    confirm(
        run(
            runtime,
            "create",
            &["--preset", preset.as_arg()],
            &paths,
            cancel.clone(),
        )
        .await?,
        "created",
    )?;
    stage.publish(runtime, &archive, &target, &cancel)?;

    output(Created {
        archive: relative,
        created: true,
    })
}

pub(super) async fn extract(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let ExtractInput {
        archive,
        destination,
    } = input(arguments)?;
    let _write = runtime.write_lock().lock().await;
    let path = archive_path(runtime, &archive)?;
    let target = runtime.new_path(&destination)?;
    let relative_archive = workspace_path(runtime, &path)?;
    let relative_destination = workspace_path(runtime, &target)?;
    let stage = StagedOutput::new(&target)?;
    stage.require_folder_publication()?;
    confirm(
        run(
            runtime,
            "extract",
            &[],
            &[&path, &stage.path],
            cancel.clone(),
        )
        .await?,
        "extracted",
    )?;
    stage.publish(runtime, &destination, &target, &cancel)?;

    output(Extracted {
        archive: relative_archive,
        destination: relative_destination,
        extracted: true,
    })
}

fn archive_path(runtime: &Runtime, archive: &str) -> Result<PathBuf, String> {
    let path = runtime.read_path(archive)?;
    if !path.is_file() {
        return Err("archive must be an existing workspace file".to_owned());
    }
    Ok(path)
}

async fn run<T: serde::de::DeserializeOwned>(
    runtime: &Runtime,
    command: &str,
    options: &[&str],
    paths: &[&Path],
    cancel: CancellationToken,
) -> Result<T, String> {
    let mut args: Vec<OsString> = vec!["--json".into(), command.into()];
    args.extend(options.iter().copied().map(OsString::from));
    args.push("--".into());
    args.extend(paths.iter().map(|path| path.as_os_str().to_owned()));
    let result = runtime.run(Backend::Zip, &args, cancel).await.map_err(|error| {
        if error.contains("install the full 7-Zip CLI") || error.contains("RAR creation requires") {
            "This archive requires an external ZipWiz helper. Use a built-in format such as .zwz, .zip, .7z, or .tar.gz.".to_owned()
        } else {
            error
        }
    })?;
    backend_json("ZipWiz", &result.stdout)
}

fn confirm(receipt: Receipt, expected: &str) -> Result<(), String> {
    if receipt.action != expected {
        return Err(format!(
            "ZipWiz did not confirm the requested operation ({expected})"
        ));
    }
    Ok(())
}
