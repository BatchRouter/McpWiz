use std::ffi::OsString;
use std::path::{Component, Path};

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::runtime::{Backend, Runtime};

use super::{backend_json, input, output, read_tree, require_directory, workspace_path};

pub(crate) const NAME: &str = "watchwiz_watch";
const MIN_TIMEOUT_MS: u16 = 100;
const MAX_TIMEOUT_MS: u16 = 5000;
const MAX_EVENTS: u16 = 100;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WatchInput {
    /// Workspace-relative directory to watch. Defaults to the workspace root.
    #[serde(default = "super::root_path")]
    path: String,
    /// Capture interval after the watch starts. Defaults to 1,000 milliseconds.
    #[serde(default = "default_timeout_ms")]
    #[schemars(range(min = 100, max = 5000))]
    timeout_ms: u16,
    /// Stop after collecting this many events. Defaults to 20.
    #[serde(default = "default_max_events")]
    #[schemars(range(min = 1, max = 100))]
    max_events: u16,
    /// Observe nested directories too. Defaults to false.
    #[serde(default)]
    recursive: bool,
}

fn default_timeout_ms() -> u16 {
    1_000
}

fn default_max_events() -> u16 {
    20
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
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
    kind: Kind,
    /// Workspace-relative event paths. A complete rename has a source and destination.
    paths: Vec<String>,
    observed_at_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    rename_side: Option<RenameSide>,
}

#[derive(JsonSchema, Serialize)]
struct WatchResult {
    path: String,
    /// True if the collection reached the event limit.
    limit_reached: bool,
    events: Vec<Event>,
}

pub(crate) fn tool() -> Tool {
    super::tool::<WatchInput, WatchResult>(
        NAME,
        "Watch workspace changes",
        "Use WatchWiz to collect live changes under a workspace directory. The call ends at the earlier of the capture interval or the event limit. A successful call can return an empty event list.",
        true,
    )
}

pub(crate) async fn run(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let WatchInput {
        path,
        timeout_ms,
        max_events,
        recursive,
    } = input(arguments)?;
    if !(MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS).contains(&timeout_ms) {
        return Err(format!(
            "timeout_ms must be an integer from {MIN_TIMEOUT_MS} through {MAX_TIMEOUT_MS}"
        ));
    }
    if !(1..=MAX_EVENTS).contains(&max_events) {
        return Err(format!(
            "max_events must be an integer from 1 through {MAX_EVENTS}"
        ));
    }
    let source = if recursive {
        read_tree(runtime, path, &cancel).await?
    } else {
        runtime.read_path(&path)?
    };
    require_directory(&source)?;
    let relative = workspace_path(runtime, &source)?;
    // WatchWiz canonicalizes its watch root before reporting paths.
    let canonical = source
        .canonicalize()
        .map_err(|error| format!("Cannot resolve the watch directory: {error}"))?;
    let canonical_relative = workspace_path(runtime, &canonical)?;
    if runtime.read_path(&canonical_relative)? != canonical {
        return Err("The watch directory changed during validation".to_owned());
    }
    let mut args: Vec<OsString> = vec![
        "--json".into(),
        "--timeout-ms".into(),
        timeout_ms.to_string().into(),
        "--max-events".into(),
        max_events.to_string().into(),
    ];
    if !recursive {
        args.push("--no-recursive".into());
    }
    args.extend(["--".into(), canonical.clone().into_os_string()]);

    let collected = runtime.run(Backend::Watch, &args, cancel).await?;
    let mut events = Vec::new();
    for line in collected
        .stdout
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let mut event: Event = backend_json("WatchWiz", line)?;
        if !(1..=2).contains(&event.paths.len()) || events.len() == usize::from(max_events) {
            return Err("WatchWiz returned an unexpected event".to_owned());
        }
        for path in &mut event.paths {
            let absolute = Path::new(path);
            let rest = absolute
                .strip_prefix(&canonical)
                .map_err(|_| "WatchWiz returned a path outside the watch directory".to_owned())?;
            if !rest
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
            {
                return Err("WatchWiz returned a path outside the watch directory".to_owned());
            }
            // Removed and renamed entries may no longer exist. Validate their
            // spelling without opening anything at the reported path.
            *path = workspace_path(runtime, absolute)?;
            if path.len() > 4096 || path.chars().any(char::is_control) {
                return Err("WatchWiz returned a path that cannot be represented safely".to_owned());
            }
        }
        events.push(event);
    }
    output(WatchResult {
        path: relative,
        limit_reached: events.len() == usize::from(max_events),
        events,
    })
}
