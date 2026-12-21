use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::{backend_json, input, output};
use crate::runtime::{Backend, Runtime};

pub(super) const NAME: &str = "exewiz_inspect";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Inspect {
    /// Workspace-relative path to an .ewz or .ewiz package.
    path: String,
}

// Return only package identity and verification data. An update URL may be private.
#[derive(Deserialize, Serialize, JsonSchema)]
struct Package {
    format: String,
    id: String,
    name: String,
    version: String,
    mode: String,
    targets: Vec<String>,
    signer: Option<String>,
    digest: String,
}

pub(super) fn tool() -> Tool {
    super::tool::<Inspect, Package>(
        NAME,
        "Inspect an ExeWiz package",
        "Verify package metadata, payload integrity and any signature without installing, running or updating the app. A signing key does not establish identity.",
        true,
    )
}

pub(super) async fn inspect(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let Inspect { path } = input(arguments)?;
    let path = runtime.read_path(&path)?;
    if !path.is_file()
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("ewz") || s.eq_ignore_ascii_case("ewiz"))
    {
        return Err("Choose an .ewz or .ewiz file inside the workspace.".into());
    }
    let args = ["inspect".into(), path.into_os_string()];
    let result = runtime.run(Backend::Exe, &args, cancel).await?;
    output(backend_json::<Package>("ExeWiz", &result.stdout)?)
}
