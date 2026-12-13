use std::collections::BTreeMap;
use std::ffi::OsString;

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::runtime::{Backend, Runtime};

use super::{
    StagedOutput, backend_json, input, output, read_tree, require_outside_source, workspace_path,
};

pub(super) const NAME: &str = "copywiz_copy";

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
