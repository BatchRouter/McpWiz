use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::Path;

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::runtime::{Backend, Runtime};

use super::{backend_json, input, output, workspace_path};

pub(crate) const NAME: &str = "hashwiz_hash";
const MAX_FILES: usize = 32;
const MAX_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HashInput {
    /// Explicit workspace-relative regular files. Limit 32 files and 512 MiB total.
    #[schemars(length(min = 1, max = 32))]
    paths: Vec<String>,
    /// Digest algorithm. Defaults to BLAKE3.
    #[serde(default)]
    algorithm: Algorithm,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "lowercase")]
enum Algorithm {
    #[default]
    Blake3,
    Sha256,
}

impl Algorithm {
    fn flag(self) -> &'static str {
        match self {
            Self::Blake3 => "blake3",
            Self::Sha256 => "sha256",
        }
    }
}

#[derive(Deserialize)]
struct BackendReport {
    algorithm: Algorithm,
    files: Vec<FileHash>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct FileHash {
    path: String,
    size: u64,
    digest: String,
}

#[derive(JsonSchema, Serialize)]
struct HashResult {
    algorithm: Algorithm,
    files: Vec<FileHash>,
}

pub(crate) fn tool() -> Tool {
    super::tool::<HashInput, HashResult>(
        NAME,
        "Hash files",
        "Use HashWiz to compute BLAKE3 or SHA-256 digests for up to 32 regular workspace files with a combined size of at most 512 MiB. Directories, links and special files are rejected.",
        true,
    )
}

pub(crate) async fn run(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let HashInput { paths, algorithm } = input(arguments)?;
    if !(1..=MAX_FILES).contains(&paths.len()) {
        return Err(format!("paths must contain 1 through {MAX_FILES} files"));
    }

    let mut seen = BTreeSet::new();
    let mut entries = Vec::new();
    let mut total = 0u64;
    for path in paths {
        if cancel.is_cancelled() {
            return Err("Tool call cancelled.".to_owned());
        }
        let absolute = runtime.read_path(&path)?;
        if !seen.insert(absolute.clone()) {
            continue;
        }
        let metadata = absolute
            .symlink_metadata()
            .map_err(|error| format!("Cannot inspect the requested file: {error}"))?;
        if !metadata.is_file() {
            return Err("HashWiz requires regular files".to_owned());
        }
        total = total.saturating_add(metadata.len());
        if total > MAX_BYTES {
            return Err("HashWiz input exceeds 512 MiB".to_owned());
        }
        entries.push((absolute, metadata.len()));
    }
    let mut args: Vec<OsString> = vec![
        "--json".into(),
        "--algorithm".into(),
        algorithm.flag().into(),
        "hash".into(),
        "--".into(),
    ];
    args.extend(
        entries
            .iter()
            .map(|(path, _)| path.as_os_str().to_os_string()),
    );
    let result = runtime.run(Backend::Hash, &args, cancel).await?;
    let report: BackendReport = backend_json("HashWiz", &result.stdout)?;
    if report.algorithm != algorithm || report.files.len() != entries.len() {
        return Err("HashWiz returned an unexpected digest report".to_owned());
    }
    let mut hashes = BTreeMap::new();
    for file in report.files {
        if file.digest.len() != 64 || !file.digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("HashWiz returned an invalid digest".to_owned());
        }
        if hashes.insert(file.path.clone(), file).is_some() {
            return Err("HashWiz returned a duplicate path".to_owned());
        }
    }

    let mut files = Vec::with_capacity(entries.len());
    for (absolute, size) in entries {
        let name = absolute
            .to_str()
            .ok_or("HashWiz file path is not representable as Unicode")?;
        let mut file = hashes
            .remove(name)
            .ok_or("HashWiz omitted a requested file")?;
        let relative = workspace_path(runtime, &absolute)?;
        let current = runtime.read_path(&relative)?;
        if current != Path::new(name) || !current.is_file() || file.size != size {
            return Err("HashWiz input changed while hashing".to_owned());
        }
        file.path = relative;
        files.push(file);
    }
    output(HashResult { algorithm, files })
}
