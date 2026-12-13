use std::collections::BTreeMap;
use std::ffi::OsString;

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::runtime::{Backend, Runtime};

use super::{input, output, require_directory, workspace_path};

pub(super) const NAME: &str = "spacewiz_scan";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ScanInput {
    /// Workspace-relative directory. Defaults to the workspace root.
    #[serde(default = "super::root_path")]
    path: String,
    /// Optional worker count. SpaceWiz selects the count by default.
    #[schemars(range(min = 1, max = 64))]
    threads: Option<u8>,
}

#[derive(Debug, JsonSchema, Serialize)]
struct ScanResult {
    path: String,
    apparent_bytes: u64,
    files: u64,
    directories: u64,
    links_skipped: u64,
    mounts_skipped: u64,
    errors: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    first_results_ms: Option<f64>,
    elapsed_ms: f64,
    /// False when SpaceWiz reported a partial scan.
    complete: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    diagnostics: Vec<String>,
}

pub(super) fn tool() -> Tool {
    super::tool::<ScanInput, ScanResult>(
        NAME,
        "Scan directory size",
        "Measure apparent bytes and count files and directories under a workspace directory with SpaceWiz. Returns totals and any partial-scan diagnostics.",
        true,
    )
}

pub(super) async fn scan(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let ScanInput { path, threads } = input(arguments)?;
    let path = runtime.read_path(&path)?;
    require_directory(&path)?;
    let relative = workspace_path(runtime, &path)?;
    let mut args = Vec::<OsString>::new();
    if let Some(threads) = threads {
        if !(1..=64).contains(&threads) {
            return Err("threads must be an integer from 1 through 64".to_owned());
        }
        args.extend(["--threads".into(), threads.to_string().into()]);
    }
    args.extend(["--".into(), path.into_os_string()]);
    let scan = runtime.run(Backend::Space, &args, cancel).await?;
    output(parse_scan(
        relative,
        &scan.stdout,
        scan.status.success(),
        &scan.stderr,
    )?)
}

fn parse_scan(
    path: String,
    stdout: &[u8],
    complete: bool,
    stderr: &[u8],
) -> Result<ScanResult, String> {
    let text = std::str::from_utf8(stdout).map_err(|_| "SpaceWiz returned invalid UTF-8")?;
    let fields = text
        .lines()
        .filter_map(|line| line.split_once('='))
        .collect::<BTreeMap<_, _>>();
    let int = |key| {
        fields
            .get(key)
            .and_then(|value| value.parse::<u64>().ok())
            .ok_or_else(|| format!("SpaceWiz did not report a valid {key}"))
    };
    let duration = |key| {
        fields
            .get(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value >= 0.0)
            .ok_or_else(|| format!("SpaceWiz did not report a valid {key}"))
    };
    let errors = int("errors")?;
    Ok(ScanResult {
        path,
        apparent_bytes: int("apparent_bytes")?,
        files: int("files")?,
        directories: int("directories")?,
        links_skipped: int("links_skipped")?,
        mounts_skipped: int("mounts_skipped")?,
        errors,
        first_results_ms: fields
            .contains_key("first_results_ms")
            .then(|| duration("first_results_ms"))
            .transpose()?,
        elapsed_ms: duration("elapsed_ms")?,
        complete: complete && errors == 0,
        diagnostics: String::from_utf8_lossy(stderr)
            .lines()
            .take(20)
            .map(str::to_owned)
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_parses_partial_crlf_report_with_literal_path() {
        let report = b"path=C:\\any=path\r\napparent_bytes=85\r\nfiles=2\r\ndirectories=1\r\nlinks_skipped=1\r\nmounts_skipped=0\r\nerrors=1\r\nelapsed_ms=23.45\r\n";
        let scan = parse_scan("any=path".to_owned(), report, false, b"access denied\n").unwrap();
        assert_eq!(scan.path, "any=path");
        assert_eq!(scan.apparent_bytes, 85);
        assert_eq!(scan.elapsed_ms, 23.45);
        assert_eq!(scan.first_results_ms, None);
        assert_eq!(scan.diagnostics, ["access denied"]);
        assert!(!scan.complete);
    }

    #[test]
    fn scan_rejects_success_output_missing_scanner_metrics() {
        assert!(parse_scan(".".to_owned(), b"path=sample\n", true, b"").is_err());
    }
}
