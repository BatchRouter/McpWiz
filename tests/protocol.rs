use std::{env, fs, path::Path, process::Stdio, time::Duration};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};

const CLIENT: &str = "mcpwiz-wire-test";
const LEGACY: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
const CURRENT: &str = "2026-07-28";
const READ_TOOLS: [&str; 6] = [
    "wiz_status",
    "spacewiz_scan",
    "searchwiz_search",
    "zipwiz_list",
    "zipwiz_test",
    "benchwiz_read_report",
];
const WRITE_TOOLS: [&str; 3] = ["copywiz_copy", "zipwiz_create", "zipwiz_extract"];

struct Wire {
    child: Child,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
    next_id: u32,
    modern: bool,
}

impl Wire {
    fn launch(root: &Path, write: bool, modern: bool) -> Self {
        Self::launch_with(root, write.then_some("--allow-write"), modern)
    }

    fn launch_with(root: &Path, write_flag: Option<&str>, modern: bool) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mcpwiz"));
        command
            .arg("--root")
            .arg(root)
            .current_dir(root)
            .env("PATH", ".")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true);
        if let Some(flag) = write_flag {
            command.arg(flag);
        }
        let mut child = command.spawn().unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap()).lines();
        Self {
            child,
            input,
            output,
            next_id: 0,
            modern,
        }
    }

    async fn send(&mut self, message: Value) {
        let mut bytes = serde_json::to_vec(&message).unwrap();
        bytes.push(b'\n');
        self.input.write_all(&bytes).await.unwrap();
        self.input.flush().await.unwrap();
    }

    async fn request(&mut self, method: &str, mut params: Value) -> Value {
        self.next_id += 1;
        if self.modern {
            params["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion": CURRENT,
                "io.modelcontextprotocol/clientInfo": { "name": CLIENT, "version": "1.0.0" },
                "io.modelcontextprotocol/clientCapabilities": {},
            });
        }
        self.send(json!({
            "jsonrpc": "2.0",
            "id": self.next_id,
            "method": method,
            "params": params,
        }))
        .await;
        let line = timeout(Duration::from_secs(8), self.output.next_line())
            .await
            .expect("MCP reply timed out")
            .expect("MCP stdout should be readable")
            .expect("MCP stdout closed before replying");
        let response: Value = serde_json::from_str(&line).expect("stdout is MCP JSON only");
        assert_eq!(response["jsonrpc"], "2.0");
        assert_eq!(response["id"], self.next_id);
        response
    }

    async fn init(&mut self, version: &str) {
        let response = self
            .request(
                "initialize",
                json!({
                    "protocolVersion": version,
                    "clientInfo": { "name": CLIENT, "version": "1.0.0" },
                    "capabilities": {},
                }),
            )
            .await;
        assert_eq!(response["result"]["protocolVersion"], version, "{response}");
        assert_eq!(response["result"]["serverInfo"]["name"], "mcpwiz");
        assert!(response["result"]["capabilities"]["tools"].is_object());
        self.send(json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
        }))
        .await;
    }

    async fn call(&mut self, name: &str, args: Value) -> Value {
        self.request("tools/call", json!({ "name": name, "arguments": args }))
            .await
    }

    async fn check_list(&mut self, write: bool) {
        let response = self.request("tools/list", json!({})).await;
        let tools = response["result"]["tools"].as_array().expect("tool list");
        assert_eq!(
            tools.len(),
            READ_TOOLS.len() + if write { WRITE_TOOLS.len() } else { 0 }
        );
        for expected in READ_TOOLS {
            let tool = tools
                .iter()
                .find(|tool| tool["name"] == expected)
                .unwrap_or_else(|| panic!("missing tool {expected}"));
            assert_eq!(tool["inputSchema"]["type"], "object");
            assert_eq!(tool["annotations"]["readOnlyHint"], true);
        }
        for expected in WRITE_TOOLS {
            let tool = tools.iter().find(|tool| tool["name"] == expected);
            assert_eq!(tool.is_some(), write);
            if let Some(tool) = tool {
                assert_eq!(tool["annotations"]["readOnlyHint"], false);
                assert_eq!(tool["annotations"]["destructiveHint"], false);
            }
        }
    }

    async fn finish(self) {
        let Self {
            mut child,
            input,
            mut output,
            ..
        } = self;
        drop(input);
        let status = timeout(Duration::from_secs(8), child.wait())
            .await
            .expect("server should close when MCP stdin closes")
            .unwrap();
        assert!(status.success());
        assert_eq!(output.next_line().await.unwrap(), None);
    }
}

#[tokio::test]
async fn legacy_initialization_lists_read_only_tools() {
    let workspace = tempfile::tempdir().unwrap();
    for version in LEGACY {
        let mut wire = Wire::launch(workspace.path(), false, false);
        wire.init(version).await;
        wire.check_list(false).await;
        let write = wire
            .call(
                "copywiz_copy",
                json!({ "source": "input", "destination": "output" }),
            )
            .await;
        assert_eq!(write["error"]["code"], -32602);
        let status = wire.call("wiz_status", json!({})).await;
        assert_eq!(status["result"]["isError"], false);
        let fallback: Value =
            serde_json::from_str(status["result"]["content"][0]["text"].as_str().unwrap())
                .expect("legacy clients receive a JSON text fallback");
        assert_eq!(fallback["allow_write"], false);
        wire.finish().await;
    }
}

#[tokio::test]
async fn explicit_write_values_select_the_tool_set() {
    let workspace = tempfile::tempdir().unwrap();
    for (flag, write) in [("--allow-write=false", false), ("--allow-write=true", true)] {
        let mut wire = Wire::launch_with(workspace.path(), Some(flag), false);
        wire.init(LEGACY[0]).await;
        wire.check_list(write).await;
        wire.finish().await;
    }
}

#[tokio::test]
async fn discovery_calls_tools_without_initialization_or_installed_backends() {
    let workspace = tempfile::tempdir().unwrap();
    let local_launcher = workspace
        .path()
        .join(format!("spacewiz-scan{}", env::consts::EXE_SUFFIX));
    fs::write(&local_launcher, b"local fixture").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&local_launcher, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let mut wire = Wire::launch(workspace.path(), true, true);
    let discover = wire.request("server/discover", json!({})).await;
    let info = &discover["result"];
    assert_eq!(
        info["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "mcpwiz",
        "{discover}"
    );
    assert_eq!(
        info["supportedVersions"],
        json!([LEGACY[0], LEGACY[1], LEGACY[2], LEGACY[3], CURRENT])
    );
    wire.check_list(true).await;

    let status = wire.call("wiz_status", json!({})).await;
    let content = &status["result"]["structuredContent"];
    assert_eq!(content["allow_write"], true);
    let projects = content["projects"].as_object().unwrap();
    assert_eq!(projects.len(), 10);
    for name in [
        "spacewiz",
        "searchwiz",
        "copywiz",
        "zipwiz",
        "grepwiz",
        "hashwiz",
        "watchwiz",
    ] {
        assert_eq!(projects[name]["available"], false);
        assert_eq!(projects[name]["override_flag"], format!("--{name}"));
    }
    assert_eq!(projects["copywiz"]["sync_preview"], false);
    assert_eq!(projects["benchwiz"]["read_report"], true);
    assert_eq!(
        projects["startwiz"]["website"],
        "https://batchrouter.github.io/StartWiz/"
    );
    assert!(
        projects["corewiz"]["research"]
            .as_str()
            .unwrap()
            .ends_with("#research")
    );

    let no_backend = wire.call("spacewiz_scan", json!({"path": "."})).await;
    assert_eq!(no_backend["result"]["isError"], true, "{no_backend}");
    assert!(
        no_backend["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("SpaceWiz executable unavailable"),
        "{no_backend}"
    );
    let escape = wire.call("spacewiz_scan", json!({"path": "../"})).await;
    assert_eq!(escape["result"]["isError"], true, "{escape}");
    assert!(
        escape["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("workspace-relative"),
        "{escape}"
    );
    let extra = wire.call("wiz_status", json!({"unexpected": true})).await;
    assert_eq!(extra["result"]["isError"], true, "{extra}");
    wire.finish().await;
}

#[tokio::test]
async fn search_kind_is_optional_and_accepts_tool_facing_values() {
    let workspace = tempfile::tempdir().unwrap();
    let mut wire = Wire::launch(workspace.path(), false, true);
    let listed = wire.request("tools/list", json!({})).await;
    let tool = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "searchwiz_search")
        .unwrap();
    let schema = &tool["inputSchema"];
    assert!(schema["properties"]["kind"].is_object(), "{schema}");
    assert_eq!(schema["required"], json!(["query"]));

    for (kind, expected) in [
        ("file", "SearchWiz executable unavailable"),
        ("folder", "SearchWiz executable unavailable"),
        ("directory", "Invalid tool arguments"),
    ] {
        let response = wire
            .call("searchwiz_search", json!({"query": "notes", "kind": kind}))
            .await;
        assert_eq!(response["result"]["isError"], true, "{response}");
        assert!(
            response["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains(expected),
            "{response}"
        );
    }
    wire.finish().await;
}

#[tokio::test]
async fn report_reading_is_bounded_and_stays_within_the_workspace() {
    let workspace = tempfile::tempdir().unwrap();
    let bench = json!({
        "label": "fixture",
        "samples_ns": [20],
        "statistics": {"median_ns": 20.0, "mad_ns": 0.0, "p95_ns": 20, "min_ns": 20, "max_ns": 20}
    });
    let report = json!({
        "schema_version": 1,
        "mode": "run",
        "warmup": 0,
        "repeat": 1,
        "benchmarks": [bench]
    });
    fs::write(workspace.path().join("report.json"), report.to_string()).unwrap();
    fs::write(
        workspace.path().join("oversized.json"),
        vec![b' '; 2 * 1024 * 1024 + 1],
    )
    .unwrap();
    let mut unsupported = report.clone();
    unsupported["schema_version"] = json!(2);
    fs::write(
        workspace.path().join("unsupported.json"),
        unsupported.to_string(),
    )
    .unwrap();

    let mut wire = Wire::launch(workspace.path(), false, true);
    assert_eq!(
        wire.call("benchwiz_read_report", json!({"path": "report.json"}))
            .await["result"]["structuredContent"],
        json!({"path": "report.json", "report": report})
    );
    for (path, reason) in [
        ("../report.json", "workspace-relative"),
        ("oversized.json", "2 MiB limit"),
        ("unsupported.json", "schema version 1"),
    ] {
        let response = wire
            .call("benchwiz_read_report", json!({"path": path}))
            .await;
        assert_eq!(response["result"]["isError"], true, "{response}");
        assert!(
            response["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains(reason),
            "{response}"
        );
    }
    wire.finish().await;
}

#[test]
fn cli_requires_a_root_and_bounds_the_startup_limits() {
    let executable = env!("CARGO_BIN_EXE_mcpwiz");
    let version = std::process::Command::new(executable)
        .arg("--version")
        .output()
        .unwrap();
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        format!("mcpwiz {}", env!("CARGO_PKG_VERSION"))
    );
    assert!(version.stderr.is_empty());

    let no_root = std::process::Command::new(executable).output().unwrap();
    assert!(!no_root.status.success());
    assert!(no_root.stdout.is_empty());
    assert!(String::from_utf8_lossy(&no_root.stderr).contains("--root"));
    let workspace = tempfile::tempdir().unwrap();
    for (flag, value) in [
        ("--timeout-seconds", "0"),
        ("--max-tree-entries", "20000001"),
    ] {
        let invalid = std::process::Command::new(executable)
            .arg("--root")
            .arg(workspace.path())
            .args([flag, value])
            .output()
            .unwrap();
        assert!(!invalid.status.success(), "{flag} accepted {value}");
        assert!(invalid.stdout.is_empty());
    }
}
