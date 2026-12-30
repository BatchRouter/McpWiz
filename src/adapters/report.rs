use std::{fs::File, io::Read};

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::runtime::{MAX_OUTPUT, Runtime};

use super::{input, output, workspace_path};

pub(super) const NAME: &str = "benchwiz_read_report";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReportInput {
    /// Existing workspace-relative BenchWiz JSON report.
    path: String,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Run,
    Compare,
    Io,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Statistics {
    median_ns: f64,
    mad_ns: f64,
    p95_ns: u64,
    min_ns: u64,
    max_ns: u64,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Benchmark {
    label: String,
    samples_ns: Vec<u64>,
    statistics: Statistics,
    #[serde(skip_serializing_if = "Option::is_none")]
    relative_to_first: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes_per_sample: Option<u64>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Report {
    schema_version: u32,
    mode: Mode,
    warmup: u32,
    repeat: u32,
    benchmarks: Vec<Benchmark>,
}

#[derive(JsonSchema, Serialize)]
struct ReportResult {
    path: String,
    report: Report,
}

pub(super) fn tool() -> Tool {
    super::tool::<ReportInput, ReportResult>(
        NAME,
        "Read a BenchWiz report",
        "Read recorded measurements from an existing BenchWiz JSON report in the workspace.",
        true,
    )
}

pub(super) async fn read_report(runtime: &Runtime, arguments: Value) -> Result<Value, String> {
    let ReportInput { path } = input(arguments)?;
    let file = runtime.read_path(&path)?;
    if !file.is_file() {
        return Err("path must be an existing BenchWiz report file".to_owned());
    }
    let path = workspace_path(runtime, &file)?;
    tokio::task::spawn_blocking(move || {
        let reader =
            File::open(file).map_err(|error| format!("Cannot open the report: {error}"))?;
        let mut bytes = Vec::new();
        reader
            .take((MAX_OUTPUT + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("Cannot read the report: {error}"))?;
        if bytes.len() > MAX_OUTPUT {
            return Err("The BenchWiz report exceeds the 2 MiB limit".to_owned());
        }
        let report: Report = serde_json::from_slice(&bytes).map_err(|error| {
            format!(
                "Invalid BenchWiz JSON report {}",
                super::json_location(&error)
            )
        })?;
        if report.schema_version != 1
            || report.repeat == 0
            || report.benchmarks.is_empty()
            || report
                .benchmarks
                .iter()
                .any(|benchmark| benchmark.samples_ns.len() != report.repeat as usize)
        {
            return Err("Expected a complete BenchWiz report using schema version 1".to_owned());
        }
        output(ReportResult { path, report })
    })
    .await
    .map_err(|_| "Could not finish reading the BenchWiz report".to_owned())?
}
