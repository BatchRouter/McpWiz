use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::{backend_json, input, output};
use crate::runtime::{Backend, Runtime};

pub(super) const NAME: &str = "exewiz_inspect";
pub(super) const TEST: &str = "exewiz_test";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Inspect {
    /// Workspace-relative path to an .ewz or .ewiz package.
    path: String,
}

// Return only package identity and verification data. An update URL may be private.
#[derive(Deserialize, Serialize, JsonSchema)]
struct Package {
    format: String,
    id: String,
    name: String,
    version: String,
    mode: String,
    targets: Vec<String>,
    signer: Option<String>,
    digest: String,
}

pub(super) fn tool() -> Tool {
    super::tool::<Inspect, Package>(
        NAME,
        "Inspect an ExeWiz package",
        "Verify package metadata, payload integrity and any signature without installing, running or updating the app. A signing key does not establish identity.",
        true,
    )
}

fn package_path(runtime: &Runtime, arguments: Value) -> Result<std::path::PathBuf, String> {
    let Inspect { path } = input(arguments)?;
    let path = runtime.read_path(&path)?;
    if !path.is_file()
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("ewz") || s.eq_ignore_ascii_case("ewiz"))
    {
        return Err("Choose an .ewz or .ewiz file inside the workspace.".into());
    }
    Ok(path)
}

pub(super) async fn inspect(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let path = package_path(runtime, arguments)?;
    let args = ["inspect".into(), path.into_os_string()];
    let result = runtime.run(Backend::Exe, &args, cancel).await?;
    output(backend_json::<Package>("ExeWiz", &result.stdout)?)
}

#[derive(Deserialize, Serialize, JsonSchema)]
struct Target {
    target: String,
    entry: String,
    files: u64,
    bytes: u64,
}

#[derive(Deserialize, Serialize, JsonSchema)]
struct Report {
    info: Package,
    results: Vec<Target>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
struct TestResult {
    ok: bool,
    executed: bool,
    report: Report,
}

pub(super) fn test_tool() -> Tool {
    super::tool::<Inspect, TestResult>(
        TEST,
        "Test all EWZ targets",
        "Verify and temporarily extract each packaged build with ExeWiz. Return per-target file counts and bytes. Never launch, install or update the app. Extraction cannot prove runtime compatibility.",
        true,
    )
}

fn checked_report(bytes: &[u8]) -> Result<Value, String> {
    let result = backend_json::<TestResult>("ExeWiz", bytes)?;
    let info = &result.report.info;
    let targets = &result.report.results;
    if !result.ok
        || result.executed
        || targets.is_empty()
        || targets.len() != info.targets.len()
        || targets
            .iter()
            .zip(&info.targets)
            .enumerate()
            .any(|(i, (row, expected))| {
                row.target != *expected
                    || expected.is_empty()
                    || info.targets[..i].contains(expected)
                    || row.entry.is_empty()
                    || row.files == 0
            })
    {
        return Err("ExeWiz did not confirm a complete non-executing test.".into());
    }
    output(result)
}

pub(super) async fn test(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let path = package_path(runtime, arguments)?;
    let args = ["test".into(), path.into_os_string(), "--json".into()];
    let result = runtime.run(Backend::Exe, &args, cancel).await?;
    checked_report(&result.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_complete_non_executing_reports_are_returned() {
        let report = json!({
            "ok": true, "executed": false,
            "report": {
                "info": {
                    "format":"exewiz-1", "id":"org.test.app", "name":"Test", "version":"1.0.0",
                    "mode":"run", "targets":["linux-x64","windows-x64"], "signer":null,
                    "digest":"example", "update":"private-channel"
                },
                "results":[
                    {"target":"linux-x64","entry":"app","files":2,"bytes":42},
                    {"target":"windows-x64","entry":"app.exe","files":3,"bytes":63}
                ]
            }
        });
        let parse = |value: &Value| checked_report(&serde_json::to_vec(value).unwrap());
        let safe = parse(&report).unwrap();
        assert_eq!(safe["report"]["results"], report["report"]["results"]);
        assert!(!safe.to_string().contains("private-channel"));
        for (field, bad) in [
            ("/executed", json!(true)),
            ("/ok", json!(false)),
            ("/report/results", json!([])),
            ("/report/info/targets", json!(["linux-x64"])),
            ("/report/results/1/target", json!("macos-x64")),
            ("/report/results/0/files", json!(0)),
            ("/report/results/0/entry", json!("")),
        ] {
            let mut changed = report.clone();
            *changed.pointer_mut(field).unwrap() = bad;
            assert!(parse(&changed).is_err(), "{field}");
        }
    }
}
