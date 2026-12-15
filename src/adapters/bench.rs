use std::ffi::OsString;

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::runtime::{Backend, Runtime};

pub(crate) const NAME: &str = "benchwiz_io";

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
struct IoInput {
    /// MiB written and read in each round.
    #[schemars(range(min = 1, max = 64))]
    size_mib: u32,
    /// Recorded rounds.
    #[schemars(range(min = 1, max = 10))]
    repeat: u32,
    /// Unrecorded warmup rounds.
    #[schemars(range(min = 0, max = 3))]
    warmup: u32,
}

impl Default for IoInput {
    fn default() -> Self {
        Self {
            size_mib: 8,
            repeat: 3,
            warmup: 1,
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
struct IoResult {
    schema_version: u32,
    mode: String,
    repeat: u32,
    warmup: u32,
    benchmarks: Vec<Benchmark>,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
struct Benchmark {
    label: String,
    samples_ns: Vec<u64>,
    bytes_per_sample: usize,
    statistics: Statistics,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
struct Statistics {
    median_ns: f64,
    mad_ns: f64,
    p95_ns: u64,
    min_ns: u64,
    max_ns: u64,
}

pub(crate) fn tool() -> Tool {
    super::tool::<IoInput, IoResult>(
        NAME,
        "Measure temporary-file I/O",
        "Measure synced sequential writes and immediately cached reads in McpWiz’s private temporary directory with BenchWiz. This measures the filesystem that stores the temporary directory and creates a short-lived file. Requires --allow-write. No commands or paths are accepted.",
        false,
    )
}

pub(crate) async fn run(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    if !runtime.allow_write() {
        return Err("Temporary-file I/O requires --allow-write.".into());
    }
    let options: IoInput = super::input(arguments)?;
    let args = benchmark_args(&options)?;
    let response = runtime.run(Backend::Bench, &args, cancel).await?;
    let report: IoResult = super::backend_json("BenchWiz", &response.stdout)?;
    if report.schema_version != 1
        || report.mode != "io"
        || report.repeat != options.repeat
        || report.warmup != options.warmup
        || report.benchmarks.len() != 2
        || report.benchmarks.iter().any(|benchmark| {
            benchmark.samples_ns.len() != options.repeat as usize
                || benchmark.bytes_per_sample != options.size_mib as usize * 1_048_576
        })
    {
        return Err("BenchWiz returned an unexpected I/O report.".into());
    }
    super::output(report)
}

fn benchmark_args(options: &IoInput) -> Result<Vec<OsString>, String> {
    let IoInput {
        size_mib,
        repeat,
        warmup,
    } = *options;
    if !(1..=64).contains(&size_mib) || !(1..=10).contains(&repeat) || warmup > 3 {
        return Err("Choose size_mib 1–64, repeat 1–10 and warmup 0–3.".into());
    }
    Ok(vec![
        "io".into(),
        "--directory".into(),
        ".".into(),
        "--size-mib".into(),
        size_mib.to_string().into(),
        "--repeat".into(),
        repeat.to_string().into(),
        "--warmup".into(),
        warmup.to_string().into(),
        "--json".into(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn limits_expensive_runs_and_accepts_no_path_or_command() {
        for request in [
            json!({"command": "echo unwanted"}),
            json!({"directory": "."}),
        ] {
            assert!(super::super::input::<IoInput>(request).is_err());
        }
        for request in [
            json!({"size_mib": 65}),
            json!({"repeat": 0}),
            json!({"warmup": 4}),
        ] {
            let options = super::super::input::<IoInput>(request).unwrap();
            assert!(benchmark_args(&options).is_err());
        }
        let args = benchmark_args(&IoInput::default()).unwrap();
        assert_eq!(&args[..3], ["io", "--directory", "."]);
    }
}
