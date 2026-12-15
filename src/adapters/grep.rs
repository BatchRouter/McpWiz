use std::ffi::OsString;
use std::path::Path;

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::runtime::{Backend, Runtime};

use super::{backend_json, input, output, read_tree, workspace_path};

pub(crate) const NAME: &str = "grepwiz_search";
const MAX_LIMIT: u16 = 100;
const MAX_PATTERN_CHARS: usize = 1024;
const MAX_TEXT_CHARS: usize = 2048;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GrepInput {
    /// Text or Rust regular expression to match.
    #[schemars(length(min = 1, max = 1024))]
    pattern: String,
    /// Workspace-relative file or directory. Defaults to the workspace root.
    #[serde(default = "super::root_path")]
    path: String,
    /// Match literal text. Set to false to use a Rust regular expression.
    #[serde(default = "literal_by_default")]
    literal: bool,
    /// Ignore case when matching.
    #[serde(default)]
    ignore_case: bool,
    /// Maximum matching lines returned. Defaults to 30.
    #[serde(default = "default_limit")]
    #[schemars(range(min = 1, max = 100))]
    limit: u16,
}

fn literal_by_default() -> bool {
    true
}

fn default_limit() -> u16 {
    30
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum BackendRecord {
    Match {
        path: String,
        path_bytes_base64: Option<String>,
        line_number: u64,
        text: String,
    },
    Error {
        path: Option<String>,
        message: String,
    },
}

#[derive(JsonSchema, Serialize)]
struct GrepResult {
    path: String,
    /// True if the search stopped after reaching the requested limit.
    limit_reached: bool,
    matches: Vec<GrepMatch>,
}

#[derive(JsonSchema, Serialize)]
struct GrepMatch {
    path: String,
    line_number: u64,
    text: String,
    /// True if the returned text is a prefix of the matching line.
    text_truncated: bool,
}

pub(crate) fn tool() -> Tool {
    super::tool::<GrepInput, GrepResult>(
        NAME,
        "Search file contents",
        "Use GrepWiz to find matching lines in a workspace file or directory. Searches honor GrepWiz's regular ignore and hidden-file rules. Results contain workspace-relative paths and line numbers.",
        true,
    )
}

pub(crate) async fn run(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let GrepInput {
        pattern,
        path,
        literal,
        ignore_case,
        limit,
    } = input(arguments)?;
    if pattern.is_empty() || pattern.contains('\0') || pattern.chars().count() > MAX_PATTERN_CHARS {
        return Err("pattern must contain 1 through 1,024 characters without NUL".to_owned());
    }
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(format!(
            "limit must be an integer from 1 through {MAX_LIMIT}"
        ));
    }
    let source = read_tree(runtime, path, &cancel).await?;
    let path = workspace_path(runtime, &source)?;
    let mut args: Vec<OsString> = vec![
        "--json".into(),
        "--max-matches".into(),
        limit.to_string().into(),
    ];
    if literal {
        args.push("--literal".into());
    }
    if ignore_case {
        args.push("--ignore-case".into());
    }
    args.extend(["--".into(), pattern.into(), source.clone().into_os_string()]);

    let found = runtime.run(Backend::Grep, &args, cancel).await?;
    let mut matches = Vec::new();
    for line in found
        .stdout
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        match backend_json::<BackendRecord>("GrepWiz", line)? {
            BackendRecord::Match {
                path,
                path_bytes_base64,
                line_number,
                mut text,
            } => {
                if path_bytes_base64.is_some() {
                    return Err(
                        "GrepWiz found a path that cannot be represented as Unicode".to_owned()
                    );
                }
                let absolute = Path::new(&path);
                if !absolute.starts_with(&source) {
                    return Err("GrepWiz returned a path outside the search path".to_owned());
                }
                let relative = workspace_path(runtime, absolute)?;
                if runtime.read_path(&relative)? != absolute || !absolute.is_file() {
                    return Err(
                        "GrepWiz returned a matching file that changed during the search"
                            .to_owned(),
                    );
                }
                let end = text
                    .char_indices()
                    .nth(MAX_TEXT_CHARS)
                    .map(|(index, _)| index);
                if let Some(end) = end {
                    text.truncate(end);
                }
                matches.push(GrepMatch {
                    path: relative,
                    line_number,
                    text,
                    text_truncated: end.is_some(),
                });
            }
            BackendRecord::Error { path: Some(_), .. } => {
                return Err("GrepWiz could not read a file in the requested path".to_owned());
            }
            BackendRecord::Error { message, .. } => {
                let message: String = message.chars().take(512).collect();
                return Err(format!("GrepWiz could not complete the search: {message}"));
            }
        }
    }
    let count = matches.len();
    if count > usize::from(limit)
        || !matches!((found.status.code(), count), (Some(0), 1..) | (Some(1), 0))
    {
        return Err("GrepWiz returned an unexpected search result".to_owned());
    }
    output(GrepResult {
        path,
        limit_reached: count == usize::from(limit),
        matches,
    })
}
