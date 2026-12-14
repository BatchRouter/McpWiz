use std::{ffi::OsString, path::Path};

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::runtime::{Backend, Runtime};

use super::{backend_json, input, output, workspace_path};

pub(super) const NAME: &str = "hashwiz_hash";

#[derive(Clone, Copy, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Algorithm {
    #[default]
    Blake3,
    Sha256,
}

impl Algorithm {
    fn as_arg(self) -> &'static str {
        match self {
            Self::Blake3 => "blake3",
            Self::Sha256 => "sha256",
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HashInput {
    /// Existing workspace-relative files to hash.
    #[schemars(length(min = 1, max = 16))]
    paths: Vec<String>,
    /// Hash algorithm. Defaults to BLAKE3.
    #[serde(default)]
    algorithm: Algorithm,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct HashFile {
    path: String,
    size: u64,
    digest: String,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct HashResult {
    algorithm: Algorithm,
    files: Vec<HashFile>,
}

pub(super) fn tool() -> Tool {
    super::tool::<HashInput, HashResult>(
        NAME,
        "Hash files",
        "Calculate BLAKE3 or SHA-256 digests for existing workspace files.",
        true,
    )
}

pub(super) async fn hash(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let HashInput { paths, algorithm } = input(arguments)?;
    if !(1..=16).contains(&paths.len()) {
        return Err("paths must contain 1 through 16 files".to_owned());
    }
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        let file = runtime.read_path(&path)?;
        if !file.is_file() {
            return Err("Hash inputs must be existing workspace files".to_owned());
        }
        if !files.contains(&file) {
            files.push(file);
        }
    }
    let mut args: Vec<OsString> = vec![
        "--json".into(),
        "--algorithm".into(),
        algorithm.as_arg().into(),
        "hash".into(),
        "--".into(),
    ];
    args.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    let response = runtime.run(Backend::Hash, &args, cancel).await?;
    let mut result: HashResult = backend_json("HashWiz", &response.stdout)?;
    if result.algorithm != algorithm || result.files.len() != files.len() {
        return Err("HashWiz did not report the requested algorithm and files".to_owned());
    }
    for file in &mut result.files {
        let absolute = Path::new(&file.path);
        let count = files.len();
        files.retain(|requested| requested != absolute);
        if files.len() == count
            || file.digest.len() != 64
            || !file.digest.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err("HashWiz returned an unexpected file or digest".to_owned());
        }
        file.path = workspace_path(runtime, absolute)?;
    }
    output(result)
}
