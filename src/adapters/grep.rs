use std::{ffi::OsString, path::Path};

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::runtime::{Backend, Runtime};

use super::{backend_ndjson, input, output, read_tree, workspace_path};

pub(super) const NAME: &str = "grepwiz_search";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SearchInput {
    /// Regular expression or literal text to find.
    #[schemars(length(min = 1, max = 1024))]
    pattern: String,
    /// Workspace-relative file or directory. Defaults to the workspace root.
    #[serde(default = "super::root_path")]
    path: String,
    /// Treat the pattern as plain text.
    #[serde(default)]
    literal: bool,
    /// Ignore case when matching.
    #[serde(default)]
    ignore_case: bool,
    /// Lines of surrounding context to return for each match.
    #[serde(default)]
    #[schemars(range(min = 0, max = 5))]
    context: u8,
    /// Maximum matching lines. Defaults to 50.
    #[serde(default = "default_limit")]
    #[schemars(range(min = 1, max = 100))]
    limit: u8,
}

fn default_limit() -> u8 {
    50
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
enum RecordKind {
    Match,
    Context,
    Error,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Record {
    #[serde(rename = "type")]
    kind: RecordKind,
    path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line_number: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes_base64: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    submatches: Option<Vec<ByteRange>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(default, skip_serializing)]
    #[schemars(skip)]
    path_bytes_base64: Option<String>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct ByteRange {
    start: usize,
    end: usize,
}

#[derive(JsonSchema, Serialize)]
struct SearchResult {
    path: String,
    records: Vec<Record>,
    /// True if the requested match limit was reached.
    limit_reached: bool,
    /// True if the backend reported a search error.
    had_errors: bool,
}

pub(super) fn tool() -> Tool {
    super::tool::<SearchInput, SearchResult>(
        NAME,
        "Search file contents",
        "Find matching lines in a workspace file or directory. Supports literal or regular-expression queries, limited context, and workspace-relative match paths.",
        true,
    )
}

pub(super) async fn search(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let options: SearchInput = input(arguments)?;
    if options.pattern.is_empty()
        || options.pattern.contains('\0')
        || options.pattern.chars().count() > 1024
    {
        return Err("pattern must contain 1 through 1,024 characters without NUL".to_owned());
    }
    if options.context > 5 || !(1..=100).contains(&options.limit) {
        return Err("context must be from 0 through 5 and limit from 1 through 100".to_owned());
    }
    let source = read_tree(runtime, options.path, &cancel).await?;
    let path = workspace_path(runtime, &source)?;
    let mut args: Vec<OsString> = vec![
        "--json".into(),
        "--context".into(),
        options.context.to_string().into(),
        "--max-matches".into(),
        options.limit.to_string().into(),
    ];
    if options.literal {
        args.push("--literal".into());
    }
    if options.ignore_case {
        args.push("--ignore-case".into());
    }
    args.extend([
        "--".into(),
        options.pattern.into(),
        source.clone().into_os_string(),
    ]);
    let result = runtime.run(Backend::Grep, &args, cancel).await?;
    let mut records = Vec::new();
    let mut matches = 0;
    for record in backend_ndjson::<Record>("GrepWiz", &result.stdout) {
        let mut record = record?;
        if matches!(record.kind, RecordKind::Match) {
            matches += 1;
            if matches > options.limit {
                return Err("GrepWiz exceeded the requested match limit".to_owned());
            }
        }
        if record.path_bytes_base64.is_some() {
            continue;
        }
        if let Some(full_path) = &record.path {
            let full_path = Path::new(full_path);
            if !full_path.starts_with(&source) {
                continue;
            }
            let relative = workspace_path(runtime, full_path)?;
            if runtime.read_path(&relative).ok().as_deref() != Some(full_path) {
                continue;
            }
            record.path = Some(relative);
        }
        records.push(record);
    }
    let had_errors = result.status.code() == Some(2);
    if had_errors && records.is_empty() {
        let stderr = String::from_utf8_lossy(&result.stderr);
        let detail: String = stderr.trim().chars().take(1024).collect();
        return Err(format!("GrepWiz could not complete the search. {detail}"));
    }
    output(SearchResult {
        path,
        records,
        limit_reached: matches == options.limit,
        had_errors,
    })
}
