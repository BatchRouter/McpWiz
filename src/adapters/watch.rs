use std::{ffi::OsString, path::Path};

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::runtime::{Backend, Runtime};

use super::{backend_ndjson, input, output, require_directory, workspace_path};

pub(super) const NAME: &str = "watchwiz_watch";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WatchInput {
    /// Workspace-relative directory to watch. Defaults to the workspace root.
    #[serde(default = "super::root_path")]
    path: String,
    /// How long to collect events after the watch starts. Defaults to 1,000 ms.
    #[serde(default = "default_duration")]
    #[schemars(range(min = 100, max = 5000))]
    duration_ms: u32,
    /// Stop after this many filesystem events. Defaults to 20.
    #[serde(default = "default_limit")]
    #[schemars(range(min = 1, max = 100))]
    limit: u8,
}

fn default_duration() -> u32 {
    1000
}

fn default_limit() -> u8 {
    20
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
enum EventKind {
    Create,
    Modify,
    Remove,
    Rename,
    Other,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "lowercase")]
enum RenameSide {
    From,
    To,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Event {
    kind: EventKind,
    paths: Vec<String>,
    observed_at_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    rename_side: Option<RenameSide>,
}

#[derive(JsonSchema, Serialize)]
struct WatchResult {
    path: String,
    events: Vec<Event>,
}

pub(super) fn tool() -> Tool {
    super::tool::<WatchInput, WatchResult>(
        NAME,
        "Watch a directory briefly",
        "Observe new filesystem events for a bounded time in one workspace directory. Includes direct children and returns workspace-relative paths.",
        true,
    )
}

pub(super) async fn watch(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let WatchInput {
        path,
        duration_ms,
        limit,
    } = input(arguments)?;
    if !(100..=5000).contains(&duration_ms) || !(1..=100).contains(&limit) {
        return Err("duration_ms must be 100 through 5,000 and limit 1 through 100".to_owned());
    }
    let directory = runtime.read_path(&path)?;
    require_directory(&directory)?;
    let directory = directory
        .canonicalize()
        .map_err(|error| format!("Cannot resolve the watched directory: {error}"))?;
    let path = workspace_path(runtime, &directory)?;
    let args: Vec<OsString> = vec![
        "--json".into(),
        "--no-recursive".into(),
        "--max-events".into(),
        limit.to_string().into(),
        "--timeout-ms".into(),
        duration_ms.to_string().into(),
        "--".into(),
        directory.clone().into_os_string(),
    ];
    let result = runtime.run(Backend::Watch, &args, cancel).await?;
    let mut events = Vec::new();
    for event in backend_ndjson::<Event>("WatchWiz", &result.stdout).take(usize::from(limit)) {
        let mut event = event?;
        let paths = event
            .paths
            .iter()
            .enumerate()
            .filter_map(|(index, path)| {
                let path = Path::new(path);
                // A removal can refer to an entry that has already disappeared.
                // Match only the watched directory and direct child names.
                let in_scope = path == directory
                    || (path.parent() == Some(directory.as_path()) && path.file_name().is_some());
                in_scope
                    .then(|| workspace_path(runtime, path).ok().map(|path| (index, path)))
                    .flatten()
            })
            .collect::<Vec<_>>();
        if paths.is_empty() {
            continue;
        }
        if matches!(event.kind, EventKind::Rename)
            && event.paths.len() == 2
            && let [(index, _)] = paths.as_slice()
        {
            event.rename_side = Some(if *index == 0 {
                RenameSide::From
            } else {
                RenameSide::To
            });
        }
        event.paths = paths.into_iter().map(|(_, path)| path).collect();
        events.push(event);
    }
    output(WatchResult { path, events })
}
