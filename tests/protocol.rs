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
const READ_TOOLS: [&str; 15] = [
    "exewiz_inspect",
    "exewiz_test",
    "wiz_guide",
    "startwiz_plan",
    "grepwiz_search",
    "hashwiz_hash",
    "watchwiz_watch",
    "diskwiz_plan",
    "benchwiz_read_report",
    "copywiz_sync_preview",
    "wiz_status",
    "spacewiz_scan",
    "searchwiz_search",
    "zipwiz_list",
    "zipwiz_test",
];
const WRITE_TOOLS: [&str; 4] = [
    "benchwiz_io",
    "copywiz_copy",
    "zipwiz_create",
    "zipwiz_extract",
];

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
async fn invalid_report_diagnostics_omit_workspace_values() {
    let workspace = tempfile::tempdir().unwrap();
    fs::write(
        workspace.path().join("report.json"),
        r#"{"schema_version":"synthetic-private-value"}"#,
    )
    .unwrap();
    let mut wire = Wire::launch(workspace.path(), false, false);
    wire.init(LEGACY[3]).await;
    let reply = wire
        .call("benchwiz_read_report", json!({"path":"report.json"}))
        .await;
    assert_eq!(reply["result"]["isError"], true);
    assert!(
        reply
            .to_string()
            .contains("Invalid BenchWiz JSON report at line 1 column ")
    );
    assert!(!reply.to_string().contains("synthetic-private-value"));
    wire.finish().await;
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
    assert_eq!(projects.len(), 20);
    assert_eq!(projects["exewiz"]["commands"], json!(["ewiz"]));
    assert_eq!(projects["mcpwiz"]["commands"], json!(["mwz", "mcpwiz"]));
    assert_eq!(content["tools"].as_array().unwrap().len(), 19);
    assert_eq!(
        projects["exewiz"]["operations"],
        json!([
            {"name":"exewiz_inspect","configured":false},
            {"name":"exewiz_test","configured":false}
        ])
    );
    assert_eq!(projects["taskwiz"]["operations"], json!([]));
    assert_eq!(projects["taskwiz"]["guide_only"], false);
    assert_eq!(projects["corewiz"]["guide_only"], true);
    let mut releases = 0;
    let mut targets = 0;
    let mut published = 0;
    let mut previews = 0;
    let mut files = std::collections::BTreeSet::new();
    for (id, project) in projects {
        let response = wire
            .call("wiz_guide", json!({"project":project["name"]}))
            .await;
        assert_eq!(&response["result"]["structuredContent"], project);
        assert!(project.get("installers").is_none());
        let response = wire
            .call(
                "wiz_guide",
                json!({"project":id, "include_installers":true}),
            )
            .await;
        let catalog = &response["result"]["structuredContent"]["installers"];
        assert_eq!(catalog["snapshot"], "2026-12-21");
        let packages = catalog["packages"].as_array().unwrap();
        assert!(!packages.is_empty());
        for package in packages {
            let name = project["name"].as_str().unwrap();
            let version = package["release"].as_str().unwrap();
            let file = format!("{name}-{version}-Setup.ewz");
            assert_eq!(package["file"], file);
            assert!(files.insert(file));
            assert_eq!(
                package["source_release"],
                format!("https://github.com/BatchRouter/{name}/releases/tag/{version}")
            );
            let digest = package["sha256"].as_str().unwrap();
            assert!(digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(package["bytes"].as_u64().unwrap() > 0);
            let setup = name == "StartWiz" && matches!(version, "v0.2.11" | "v0.2.13" | "v0.2.14");
            assert_eq!(package["published_setup"], setup);
            assert_eq!(package["kind"] == "Setup", setup);
            published += usize::from(setup);
            previews += usize::from(package["channel"] == "Preview");
            releases += 1;
            targets += package["targets"].as_array().unwrap().len();
        }
        assert_eq!(
            project["guide"],
            format!("https://batchrouter.github.io/DocWiz/{id}/")
        );
    }
    assert_eq!((releases, targets, published, previews), (136, 479, 3, 25));
    for (tool, args) in [
        (
            "wiz_guide",
            json!({"project":"ExeWiz","include_installers":"yes"}),
        ),
        (
            "wiz_guide",
            json!({"project":"ExeWiz","include_installers":true,"install":true}),
        ),
        ("startwiz_plan", json!({"tools":["--version"]})),
        ("startwiz_plan", json!({"tools":["ExeWiz"]})),
        ("wiz_guide", json!({"project":"unknown"})),
        ("exewiz_inspect", json!({"path":"../outside.ewz"})),
        ("exewiz_inspect", json!({"path":"."})),
        ("exewiz_test", json!({"path":"../outside.ewz"})),
        ("exewiz_test", json!({"path":"file.ewz","run":true})),
        ("exewiz_inspect", json!({"path":"file.ewz","run":true})),
        ("benchwiz_read_report", json!({"path":"../report.json"})),
    ] {
        let error = wire.call(tool, args).await;
        assert_eq!(error["result"]["isError"], true, "{error}");
    }
    for tool in [
        "apiwiz_get",
        "taskwiz_list",
        "filewiz_open",
        "keywiz_open",
        "shellwiz_preview",
    ] {
        let error = wire.call(tool, json!({})).await;
        assert_eq!(error["error"]["code"], -32602);
    }
    for name in ["spacewiz", "searchwiz", "copywiz", "zipwiz"] {
        assert_eq!(projects[name]["available"], false);
    }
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
        ("--api-url", "file:///tmp/log"),
        ("--api-url", "https://user:password@example.org/"),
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

#[cfg(windows)]
#[tokio::test]
async fn desktop_permission_is_separate_and_rejects_external_paths_and_flags() {
    let workspace = tempfile::tempdir().unwrap();
    let mut wire = Wire::launch_with(workspace.path(), Some("--allow-desktop"), true);
    let status = wire.call("wiz_status", json!({})).await;
    let content = &status["result"]["structuredContent"];
    assert_eq!(content["allow_desktop"], true);
    assert_eq!(content["allow_write"], false);
    assert_eq!(
        content["tools"].as_array().unwrap().len(),
        READ_TOOLS.len() + 3
    );
    for (name, args) in [
        ("filewiz_open", json!({"path":"../"})),
        ("keywiz_open", json!({"apply":true})),
        ("shellwiz_preview", json!({"mode":"desktop"})),
    ] {
        let project = name.split_once('_').unwrap().0;
        assert_eq!(content["projects"][project]["operations"][0]["name"], name);
        let response = wire.call(name, args).await;
        assert_eq!(response["result"]["isError"], true, "{response}");
    }
    wire.finish().await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_termination_signal_ends_the_backend_and_removes_the_staged_output() {
    use std::os::unix::fs::PermissionsExt;

    let folder = tempfile::tempdir().unwrap();
    let workspace = folder.path().join("workspace");
    fs::create_dir(&workspace).unwrap();
    fs::write(workspace.join("input.txt"), b"fixture").unwrap();
    let started = folder.path().join("started");
    let backend = folder.path().join("zwz");
    fs::write(
        &backend,
        format!(
            "#!/bin/sh\necho $$ > '{0}.tmp'\n/bin/mv '{0}.tmp' '{0}'\nexec /bin/sleep 30\n",
            started.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&backend, fs::Permissions::from_mode(0o700)).unwrap();

    let flag = format!("--zipwiz={}", backend.display());
    let mut command = Command::new(env!("CARGO_BIN_EXE_mcpwiz"));
    command
        .arg("--root")
        .arg(&workspace)
        .args(["--allow-write", &flag])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .kill_on_drop(true);
    let mut server = command.spawn().unwrap();
    let mut input = server.stdin.take().unwrap();
    let request = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "zipwiz_create",
            "arguments": { "inputs": ["input.txt"], "archive": "out.zip" },
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": CURRENT,
                "io.modelcontextprotocol/clientInfo": { "name": CLIENT, "version": "1.0.0" },
                "io.modelcontextprotocol/clientCapabilities": {},
            },
        },
    });
    input
        .write_all(format!("{request}\n").as_bytes())
        .await
        .unwrap();

    timeout(Duration::from_secs(8), async {
        while !started.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the backend should start");
    let child: i32 = fs::read_to_string(&started)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    // SAFETY: the server is a child of this test that has not been waited for.
    unsafe { libc::kill(server.id().unwrap() as i32, libc::SIGTERM) };
    let status = timeout(Duration::from_secs(8), server.wait())
        .await
        .expect("the server should stop")
        .unwrap();
    assert!(status.success());
    timeout(Duration::from_secs(8), async {
        // SAFETY: signal 0 only asks whether the process exists.
        while unsafe { libc::kill(child, 0) } == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the backend should be gone");
    let entries: Vec<_> = fs::read_dir(&workspace)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries, ["input.txt"]);
}
