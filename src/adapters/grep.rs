use std::ffi::OsString;
use std::io;
use std::path::Path;

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use crate::runtime::{Backend, Runtime};

use super::{input, output, workspace_path};

pub(crate) const NAME: &str = "grepwiz_search";
const MAX_LIMIT: u16 = 100;
const MAX_PATTERN_CHARS: usize = 1024;
const MAX_TEXT_CHARS: usize = 2048;
const MAX_RECORD_BYTES: usize = 16 * 1024 * 1024;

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
    /// Matches left out: the line is over 16 MiB, or the path fails the workspace checks.
    skipped_matches: usize,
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
    // GrepWiz does not follow links, and each result path is checked below.
    let source = runtime.read_path(&path)?;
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

    let found = runtime
        .run_with(Backend::Grep, &args, cancel, read_records)
        .await?;
    let (matches, skipped) = checked_matches(runtime, &source, found.stdout.records)?;
    let skipped = skipped + found.stdout.oversized;
    let count = matches.len() + skipped;
    if count > usize::from(limit)
        || !matches!((found.status.code(), count), (Some(0), 1..) | (Some(1), 0))
    {
        return Err("GrepWiz returned an unexpected search result".to_owned());
    }
    output(GrepResult {
        path,
        limit_reached: count == usize::from(limit),
        skipped_matches: skipped,
        matches,
    })
}

#[derive(Default)]
struct Found {
    records: Vec<BackendRecord>,
    oversized: usize,
}

/// Cut each line down as it is read, so that long lines do not fill the memory.
async fn read_records(pipe: impl AsyncRead + Unpin) -> io::Result<Found> {
    let mut pipe = BufReader::new(pipe);
    let mut found = Found::default();
    let mut line = Vec::new();
    let mut oversized = false;
    loop {
        line.clear();
        let read = (&mut pipe)
            .take(MAX_RECORD_BYTES as u64)
            .read_until(b'\n', &mut line)
            .await?;
        if read == 0 {
            return Ok(found);
        }
        if read == MAX_RECORD_BYTES && !line.ends_with(b"\n") {
            oversized = true;
            continue;
        }
        if std::mem::take(&mut oversized) {
            found.oversized += 1;
            continue;
        }
        let mut record: BackendRecord = serde_json::from_slice(&line).map_err(|error| {
            io::Error::other(format!("unexpected JSON {}", super::json_location(&error)))
        })?;
        if let BackendRecord::Match { text, .. } = &mut record
            // One character more than is returned shows that the line was cut.
            && let Some((end, _)) = text.char_indices().nth(MAX_TEXT_CHARS + 1)
        {
            text.truncate(end);
            text.shrink_to_fit();
        }
        // A valid result has at most MAX_LIMIT records. One more is enough to reject it.
        if found.records.len() <= usize::from(MAX_LIMIT) {
            found.records.push(record);
        }
    }
}

/// Returns the matches in regular workspace files and the number of the others.
fn checked_matches(
    runtime: &Runtime,
    source: &Path,
    records: Vec<BackendRecord>,
) -> Result<(Vec<GrepMatch>, usize), String> {
    let mut matches = Vec::new();
    let mut skipped = 0;
    for record in records {
        match record {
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
                if !absolute.starts_with(source) {
                    return Err("GrepWiz returned a path outside the search path".to_owned());
                }
                let relative = workspace_path(runtime, absolute)?;
                if runtime.read_path(&relative).ok().as_deref() != Some(absolute)
                    || !absolute.is_file()
                {
                    skipped += 1;
                    continue;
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
    Ok((matches, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn runtime(root: &Path) -> Runtime {
        let limit = std::time::Duration::from_secs(1);
        Runtime::new(root, false, crate::runtime::Backends::default(), limit, 10).unwrap()
    }

    fn record(path: &Path, text: &str) -> Vec<u8> {
        let record = serde_json::json!({
            "type": "match", "path": path, "line_number": 1, "text": text,
        });
        format!("{record}\n").into_bytes()
    }

    #[tokio::test]
    async fn a_very_long_line_is_cut_and_does_not_hide_other_matches() {
        let mut bytes = record(Path::new("long"), &"x".repeat(3 * 1024 * 1024));
        bytes.extend(record(Path::new("huge"), &"x".repeat(MAX_RECORD_BYTES)));
        bytes.extend(record(Path::new("short"), "needle"));
        let found = read_records(bytes.as_slice()).await.unwrap();
        assert_eq!(found.oversized, 1);
        assert!(matches!(
            found.records.as_slice(),
            [BackendRecord::Match { text: long, .. }, BackendRecord::Match { text: short, .. }]
                if long.len() == MAX_TEXT_CHARS + 1 && short == "needle"
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_in_the_folder_does_not_stop_the_search() {
        let workspace = tempfile::tempdir().unwrap();
        let runtime = runtime(workspace.path());
        let root = runtime.root();
        std::fs::write(root.join("file.txt"), b"needle").unwrap();
        std::os::unix::fs::symlink("file.txt", root.join("link.txt")).unwrap();

        // Whether GrepWiz is installed or not, the link is no reason to refuse the folder.
        let arguments = serde_json::json!({ "pattern": "needle" });
        let result = run(&runtime, arguments, CancellationToken::new()).await;
        assert!(!result.is_err_and(|error| error.contains("Links")));

        let mut bytes = record(&root.join("link.txt"), "needle");
        bytes.extend(record(&root.join("file.txt"), "needle"));
        let found = read_records(bytes.as_slice()).await.unwrap();
        let (matches, skipped) = checked_matches(&runtime, root, found.records).unwrap();
        assert_eq!(skipped, 1);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].path, "file.txt");
    }
}
