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
    /// Restrict matches to files or folders before applying the limit. Older SearchWiz builds filter a bounded candidate list.
    kind: Option<SearchKind>,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum SearchKind {
    File,
    Folder,
}

impl SearchKind {
    fn argument(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Folder => "folder",
        }
    }

    fn matches(self, kind: &BackendKind) -> bool {
        matches!(
            (self, kind),
            (Self::File, BackendKind::File) | (Self::Folder, BackendKind::Directory)
        )
    }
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
    /// More matching results may exist when the backend reaches its candidate limit.
    candidate_limit_reached: bool,
    results: Vec<Match>,
}

pub(super) fn tool() -> Tool {
    super::tool::<SearchInput, SearchResult>(
        NAME,
        "Search filenames",
        "Build a temporary SearchWiz index for one workspace directory and find matching file and directory names. Optionally restrict results to files or folders. Older versions apply the kind filter to at most 200 candidates. Returns workspace-relative paths.",
        true,
    )
}

pub(super) async fn search(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let SearchInput {
        query,
        path,
        limit,
        kind,
    } = input(arguments)?;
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
    let native_kind = if kind.is_some() {
        let help = runtime
            .run(
                Backend::Search,
                &["search".into(), "--help".into()],
                cancel.clone(),
            )
            .await?;
        supports_kind(&help.stdout)
    } else {
        false
    };

    // Index and search receive the same fresh, explicit state directory.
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

    let candidate_limit = if kind.is_some() && !native_kind {
        MAX_LIMIT
    } else {
        limit
    };
    let mut args = Vec::from(base);
    args.extend([
        "search".into(),
        "--limit".into(),
        candidate_limit.to_string().into(),
    ]);
    if let Some(kind) = kind.filter(|_| native_kind) {
        args.extend(["--kind".into(), kind.argument().into()]);
    }
    args.extend(["--".into(), query.clone().into()]);
    let found = runtime.run(Backend::Search, &args, cancel).await?;
    let hits: BackendMatches = backend_json("SearchWiz", &found.stdout)?;
    if let Some(kind) = kind.filter(|_| native_kind)
        && hits.results.iter().any(|hit| !kind.matches(&hit.kind))
    {
        return Err(format!(
            "SearchWiz returned a result outside the requested '{}' kind.",
            kind.argument()
        ));
    }
    let candidate_limit_reached = hits.results.len() >= usize::from(candidate_limit);
    let results = hits
        .results
        .into_iter()
        .take(usize::from(candidate_limit))
        .filter(|hit| kind.is_none_or(|kind| kind.matches(&hit.kind)))
        .filter_map(|hit| scoped_match(runtime, &directory, &state_path, hit))
        .take(usize::from(limit))
        .collect();
    output(SearchResult {
        path: relative,
        query,
        indexed_entries: report.entries,
        skipped: report.skipped,
        candidate_limit_reached,
        results,
    })
}

fn supports_kind(help: &[u8]) -> bool {
    String::from_utf8_lossy(help)
        .split(|c: char| c.is_ascii_whitespace() || matches!(c, '[' | ']' | '='))
        .any(|token| token == "--kind")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_probe_recognizes_the_search_option_in_usage() {
        assert!(supports_kind(
            b"search QUERY [--limit N] [--kind file|folder]"
        ));
        assert!(supports_kind(
            b"  --kind <file|folder>  Restrict the results"
        ));
        assert!(!supports_kind(b"search QUERY [--limit N]"));
        assert!(!supports_kind(b"search QUERY [--kinds LIST]"));
    }

    #[test]
    fn kind_selector_distinguishes_files_folders_and_links() {
        assert!(SearchKind::File.matches(&BackendKind::File));
        assert!(!SearchKind::Folder.matches(&BackendKind::File));
        assert!(SearchKind::Folder.matches(&BackendKind::Directory));
        assert!(!SearchKind::Folder.matches(&BackendKind::Symlink));
    }
}
