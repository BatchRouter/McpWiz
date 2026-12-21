use std::{path::Path, time::Duration};

use serde::Serialize;

use crate::{
    DEFAULT_TIMEOUT_SECONDS, DEFAULT_TREE_ENTRIES,
    runtime::{Backend, Backends, Runtime},
    server::McpWiz,
    validate_permissions,
};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Draft {
    pub root: String,
    pub allow_write: bool,
    pub allow_process_list: bool,
    pub allow_desktop: bool,
    pub urls: String,
    pub pin_backends: bool,
}

impl Draft {
    pub(super) fn new() -> Self {
        Self {
            root: String::new(),
            allow_write: false,
            allow_process_list: false,
            allow_desktop: false,
            urls: String::new(),
            pin_backends: true,
        }
    }

    pub(super) fn check(self, command: &Path) -> Result<Configs, String> {
        if self.root.trim().is_empty() {
            return Err("Choose an existing workspace folder.".into());
        }
        let urls: Vec<_> = self
            .urls
            .lines()
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(str::to_owned)
            .collect();
        validate_permissions(&urls, self.allow_desktop)?;

        let mut runtime = Runtime::new(
            Path::new(&self.root),
            self.allow_write,
            Backends::default(),
            Duration::from_secs(DEFAULT_TIMEOUT_SECONDS),
            DEFAULT_TREE_ENTRIES,
        )?;
        let root = config_path(runtime.root())?;
        let mut args = vec!["--root".into(), root.clone()];
        if self.allow_write {
            args.push("--allow-write".into());
        }
        if self.allow_process_list {
            args.push("--allow-process-list".into());
        }
        if self.allow_desktop {
            args.push("--allow-desktop".into());
        }
        for url in &urls {
            args.extend(["--api-url".into(), url.clone()]);
        }
        if self.pin_backends {
            for &backend in Backend::ALL {
                let include = match backend {
                    Backend::File | Backend::Key | Backend::Shell => self.allow_desktop,
                    Backend::Task => self.allow_process_list,
                    Backend::Api => !urls.is_empty(),
                    _ => true,
                };
                if include && let Some(path) = runtime.executables().get(backend) {
                    args.extend([format!("--{}", backend.id()), config_path(path)?]);
                }
            }
        }
        runtime.allow_process_list = self.allow_process_list;
        runtime.set_permissions(urls, self.allow_desktop);
        let server = McpWiz::new(runtime);
        let entry = StdioEntry {
            command: config_path(command)?,
            args,
        };
        Ok(Configs {
            root,
            tools: server.tool_names().map(str::to_owned).collect(),
            json: serde_json::to_string_pretty(&serde_json::json!({
                "mcpServers": {"mcpwiz": &entry}
            }))
            .map_err(|error| error.to_string())?,
            toml: toml::to_string(&Codex {
                mcp_servers: Servers { mcpwiz: &entry },
            })
            .map_err(|error| error.to_string())?,
        })
    }
}

#[derive(Serialize)]
struct StdioEntry {
    command: String,
    args: Vec<String>,
}

#[derive(Serialize)]
struct Codex<'a> {
    mcp_servers: Servers<'a>,
}

#[derive(Serialize)]
struct Servers<'a> {
    mcpwiz: &'a StdioEntry,
}

pub(super) struct Configs {
    pub root: String,
    pub tools: Vec<String>,
    pub json: String,
    pub toml: String,
}

fn config_path(path: &Path) -> Result<String, String> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        format!(
            "Choose a path representable in a client configuration. Cannot encode {}.",
            path.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_the_same_launch_arguments_in_both_formats() {
        let folder = tempfile::Builder::new()
            .prefix("space test ")
            .tempdir()
            .unwrap();
        let executable = std::env::current_exe().unwrap();
        let mut draft = Draft::new();
        draft.root = folder.path().to_str().unwrap().into();
        draft.pin_backends = false;
        let read_only = draft.clone().check(&executable).unwrap();
        assert_eq!(read_only.tools.len(), 15);
        assert!(!read_only.toml.contains("--allow-write"));
        assert!(!read_only.json.contains("--api-url"));

        draft.allow_write = true;
        draft.allow_process_list = true;
        draft.urls = "https://example.test/status?view=short".into();
        let checked = draft.check(&executable).unwrap();
        let json: serde_json::Value = serde_json::from_str(&checked.json).unwrap();
        let toml: toml::Value = toml::from_str(&checked.toml).unwrap();
        let codex = &toml["mcp_servers"]["mcpwiz"];
        let claude = &json["mcpServers"]["mcpwiz"];
        assert_eq!(claude["command"].as_str(), codex["command"].as_str());
        let args: Vec<_> = codex["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|arg| arg.as_str().unwrap())
            .collect();
        assert_eq!(claude["args"], serde_json::json!(args));
        assert_eq!(args[0], "--root");
        assert_eq!(
            args[1],
            folder.path().canonicalize().unwrap().to_str().unwrap()
        );
        assert_eq!(
            &args[2..],
            [
                "--allow-write",
                "--allow-process-list",
                "--api-url",
                "https://example.test/status?view=short"
            ]
        );
        assert!(checked.tools.iter().any(|name| name == "apiwiz_get"));
        assert!(checked.tools.iter().any(|name| name == "copywiz_copy"));
    }

    #[test]
    fn refuses_invalid_workspace_and_http_permissions() {
        let executable = std::env::current_exe().unwrap();
        let mut draft = Draft::new();
        assert!(draft.clone().check(&executable).is_err());
        draft.root = executable.to_str().unwrap().into();
        assert!(draft.clone().check(&executable).is_err());
        let root = tempfile::tempdir().unwrap();
        draft.root = root.path().to_str().unwrap().into();
        draft.urls = "https://user:pass@example.test".into();
        assert!(draft.check(&executable).is_err());
    }
}
