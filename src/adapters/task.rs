use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::{backend_json, input, output};
use crate::runtime::{Backend, Runtime};

pub(super) const NAME: &str = "taskwiz_list";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct List {
    /// Maximum number of processes, ordered by CPU use. Defaults to ten.
    #[schemars(range(min = 1, max = 50))]
    limit: Option<u8>,
    /// Return simulated activity instead of sampling this computer.
    #[serde(default)]
    demo: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
struct Snapshot {
    cpu: f32,
    memory_used: u64,
    memory_total: u64,
    tasks: Vec<Task>,
}

// Deliberately omit executable paths, parent identity and termination controls.
#[derive(Deserialize, Serialize, JsonSchema)]
struct Task {
    name: String,
    cpu: f32,
    memory: u64,
    read_per_sec: u64,
    write_per_sec: u64,
}

pub(super) fn tool() -> Tool {
    super::tool::<List, Snapshot>(
        NAME,
        "List process resource use",
        "Read CPU, memory and I/O activity for up to 50 processes on the host. This includes process names outside the workspace. No termination actions.",
        true,
    )
}

pub(super) async fn list(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let List { limit, demo } = input(arguments)?;
    let limit = limit.unwrap_or(10);
    if !(1..=50).contains(&limit) {
        return Err("Choose a limit from 1 through 50.".into());
    }
    let mut args = vec![
        "list".into(),
        "--json".into(),
        "--limit".into(),
        limit.to_string().into(),
    ];
    if demo {
        args.push("--demo".into());
    }
    let result = runtime.run(Backend::Task, &args, cancel).await?;
    let snapshot: Snapshot = backend_json("TaskWiz", &result.stdout)?;
    if snapshot.tasks.len() > usize::from(limit) {
        return Err("TaskWiz exceeded the requested process count.".into());
    }
    output(snapshot)
}
