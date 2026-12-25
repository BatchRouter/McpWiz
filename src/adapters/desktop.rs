use std::process::{Command, Stdio};

use rmcp::model::{Tool, ToolAnnotations};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{input, output, require_directory, root_path};
use crate::runtime::{Backend, Runtime};

pub(super) const FILE: &str = "filewiz_open";
pub(super) const KEY: &str = "keywiz_open";
pub(super) const SHELL: &str = "shellwiz_preview";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Folder {
    /// Existing workspace-relative folder to show to the user.
    #[serde(default = "root_path")]
    path: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Serialize, JsonSchema)]
struct Launch {
    application: &'static str,
    launched: bool,
}

fn launch_tool<T: JsonSchema + 'static>(
    name: &'static str,
    title: &'static str,
    description: &'static str,
) -> Tool {
    super::tool::<T, Launch>(name, title, description, false).with_annotations(
        ToolAnnotations::from_raw(None, Some(false), Some(false), Some(false), Some(true)),
    )
}

pub(super) fn tools() -> [Tool; 3] {
    [
        launch_tool::<Folder>(
            FILE,
            "Open FileWiz",
            "Open a Windows browser window at a workspace folder for the user. The desktop app can navigate outside the workspace.",
        ),
        launch_tool::<Empty>(
            KEY,
            "Open KeyWiz",
            "Open the shortcut editor for the user. The agent cannot apply shortcuts.",
        ),
        launch_tool::<Empty>(
            SHELL,
            "Preview ShellWiz",
            "Open a windowed preview. Never start a desktop session, replace a shell or change sign-in settings.",
        ),
    ]
}

// These user-facing apps intentionally outlive the request. They never inherit MCP
// stdio and the caller cannot supply a command, a switch or an external path.
pub(super) fn open(runtime: &Runtime, name: &str, arguments: Value) -> Result<Value, String> {
    if !runtime.allow_desktop() {
        return Err("Desktop actions require Windows and --allow-desktop.".into());
    }
    let (backend, folder) = match name {
        FILE => {
            let Folder { path } = input(arguments)?;
            let dir = runtime.read_path(&path)?;
            require_directory(&dir)?;
            (Backend::File, Some(dir))
        }
        KEY | SHELL => {
            input::<Empty>(arguments)?;
            (
                if name == KEY {
                    Backend::Key
                } else {
                    Backend::Shell
                },
                None,
            )
        }
        _ => return Err("Unknown desktop tool.".into()),
    };
    let executable = runtime.executable(backend)?;
    let mut command = Command::new(executable);
    command
        .current_dir(executable.parent().ok_or("Missing application folder.")?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = folder {
        command.arg(dir);
    }
    if backend == Backend::Shell {
        command.arg("--preview");
    }
    #[cfg(windows)]
    keep_stdio_private();
    let _window = command
        .spawn()
        .map_err(|error| format!("Cannot open {}: {error}", backend.name()))?;
    output(Launch {
        application: backend.name(),
        launched: true,
    })
}

// Windows gives a new process every inheritable handle, whatever its own streams are.
// An app holding the MCP pipes would keep the client waiting for them to close.
#[cfg(windows)]
fn keep_stdio_private() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};

    for handle in [
        std::io::stdin().as_raw_handle(),
        std::io::stdout().as_raw_handle(),
        std::io::stderr().as_raw_handle(),
    ] {
        // SAFETY: only a flag changes. A missing stream makes the call fail and nothing else.
        unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
    }
}
