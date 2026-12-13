use std::ffi::OsString;
use std::path::Path;

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::runtime::{Backend, Runtime};

use super::{backend_json, input, output, require_directory, workspace_path};

pub(super) const NAME: &str = "searchwiz_search";
const MAX_LIMIT: u16 = 200;
const MAX_QUERY_CHARS: usize = 1024;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SearchInput {
    /// Filename query for SearchWiz.
    #[schemars(length(min = 1, max = 1024))]
    query: String,
    /// Workspace-relative directory to index. Defaults to the workspace root.
    #[serde(default = "super::root_path")]
    path: String,
    /// Maximum number of matches. Defaults to 100.
    #[serde(default = "default_limit")]
    #[schemars(range(min = 1, max = 200))]
    limit: u16,
}

fn default_limit() -> u16 {
    100
}

#[derive(Deserialize)]
struct IndexReport {
    entries: u64,
    skipped: u64,
}

#[derive(Deserialize)]
struct BackendMatches {
    results: Vec<BackendMatch>,
}

#[derive(Deserialize)]
struct BackendMatch {
    path: String,
    kind: BackendKind,
    path_bytes: Option<Vec<u8>>,
    path_utf16: Option<Vec<u16>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum BackendKind {
    File,
    Directory,
    Symlink,
    Other,
}

#[derive(JsonSchema, Serialize)]
#[serde(rename_all = "lowercase")]
enum MatchKind {
    File,
    Directory,
}

#[derive(JsonSchema, Serialize)]
struct Match {
    path: String,
    kind: MatchKind,
}

#[derive(JsonSchema, Serialize)]
struct SearchResult {
    path: String,
    query: String,
    indexed_entries: u64,
    skipped: u64,
    results: Vec<Match>,
}

pub(super) fn tool() -> Tool {
    super::tool::<SearchInput, SearchResult>(
        NAME,
        "Search filenames",
        "Build a temporary SearchWiz index for one workspace directory and find matching file and directory names. Returns workspace-relative paths.",
        true,
    )
}

pub(super) async fn search(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let SearchInput { query, path, limit } = input(arguments)?;
    if query.trim().is_empty() || query.contains('\0') || query.chars().count() > MAX_QUERY_CHARS {
        return Err(
            "query must contain 1 through 1024 characters of non-blank text without NUL".to_owned(),
        );
    }
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(format!(
            "limit must be an integer from 1 through {MAX_LIMIT}"
        ));
    }

    let directory = runtime.read_path(&path)?;
    require_directory(&directory)?;
    let relative = workspace_path(runtime, &directory)?;
    // Both invocations receive the same fresh, explicit state directory.
    // SearchWiz stores its settings and SQLite database here for this call.
    let state = tempfile::Builder::new()
        .prefix("mcpwiz-search-")
        .tempdir()
        .map_err(|error| format!("Could not create temporary SearchWiz state: {error}"))?;
    let state_path = state
        .path()
        .canonicalize()
        .map_err(|error| format!("Could not resolve temporary SearchWiz state: {error}"))?;
    let base: [OsString; 3] = [
        "--json".into(),
        "--state-dir".into(),
        state_path.clone().into_os_string(),
    ];

    let args = [
        base.as_slice(),
        &[
            "index".into(),
            "--".into(),
            directory.clone().into_os_string(),
        ],
    ]
    .concat();
    let indexed = runtime.run(Backend::Search, &args, cancel.clone()).await?;
    let report: IndexReport = backend_json("SearchWiz", &indexed.stdout)?;

    let args = [
        base.as_slice(),
        &[
            "search".into(),
            "--limit".into(),
            limit.to_string().into(),
            "--".into(),
            query.clone().into(),
        ],
    ]
    .concat();
    let found = runtime.run(Backend::Search, &args, cancel).await?;
    let hits: BackendMatches = backend_json("SearchWiz", &found.stdout)?;
    let results = hits
        .results
        .into_iter()
        .filter_map(|hit| scoped_match(runtime, &directory, &state_path, hit))
        .take(usize::from(limit))
        .collect();
    output(SearchResult {
        path: relative,
        query,
        indexed_entries: report.entries,
        skipped: report.skipped,
        results,
    })
}

fn scoped_match(
    runtime: &Runtime,
    directory: &Path,
    state: &Path,
    hit: BackendMatch,
) -> Option<Match> {
    if hit.path_bytes.is_some() || hit.path_utf16.is_some() {
        return None;
    }
    let path = Path::new(&hit.path);
    if !path.starts_with(directory) || path.starts_with(state) {
        return None;
    }
    let relative = workspace_path(runtime, path).ok()?;
    let current = runtime.read_path(&relative).ok()?;
    if current != path {
        return None;
    }
    let kind = match hit.kind {
        BackendKind::File if current.is_file() => MatchKind::File,
        BackendKind::Directory if current.is_dir() => MatchKind::Directory,
        _ => return None,
    };
    Some(Match {
        path: relative,
        kind,
    })
}
