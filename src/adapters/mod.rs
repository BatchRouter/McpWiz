mod api;
mod bench;
mod catalog;
mod copy;
mod desktop;
mod disk;
mod exe;
mod grep;
mod hash;
mod installers;
mod report;
mod search;
mod space;
mod task;
mod watch;
mod zip;

pub(crate) use api::validate_url;
#[cfg(feature = "desktop")]
pub(crate) use catalog::catalog;
pub(crate) use catalog::projects;

use std::path::{Path, PathBuf};

use rmcp::handler::server::common::schema_for_type;
use rmcp::model::{Tool, ToolAnnotations};
use schemars::JsonSchema;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

use crate::runtime::Runtime;

pub(crate) fn tools(runtime: &Runtime) -> Vec<Tool> {
    let mut tools = vec![
        catalog::guide_tool(),
        exe::tool(),
        exe::test_tool(),
        catalog::plan_tool(),
        grep::tool(),
        hash::tool(),
        watch::tool(),
        report::tool(),
        disk::tool(),
        copy::preview_tool(),
        space::tool(),
        search::tool(),
        zip::list_tool(),
        zip::test_tool(),
    ];
    if runtime.allow_process_list {
        tools.push(task::tool());
    }
    if !runtime.api_urls().is_empty() {
        tools.push(api::tool());
    }
    if runtime.allow_desktop() {
        tools.extend(desktop::tools());
    }
    if runtime.allow_write() {
        tools.push(bench::tool());
        tools.extend([copy::tool(), zip::create_tool(), zip::extract_tool()]);
    }
    tools
}

pub(crate) async fn call(
    runtime: &Runtime,
    projects: &serde_json::Map<String, Value>,
    name: &str,
    arguments: Value,
    cancel: CancellationToken,
) -> Option<Result<Value, String>> {
    Some(match name {
        exe::TEST => exe::test(runtime, arguments, cancel).await,
        exe::NAME => exe::inspect(runtime, arguments, cancel).await,
        task::NAME if runtime.allow_process_list => task::list(runtime, arguments, cancel).await,
        catalog::GUIDE => catalog::guide(projects, arguments),
        catalog::PLAN => catalog::plan(runtime, arguments, cancel).await,
        grep::NAME => grep::run(runtime, arguments, cancel).await,
        hash::NAME => hash::run(runtime, arguments, cancel).await,
        watch::NAME => watch::run(runtime, arguments, cancel).await,
        report::NAME => report::read_report(runtime, arguments).await,
        disk::NAME => disk::run(runtime, arguments, cancel).await,
        copy::PREVIEW => copy::preview(runtime, arguments, cancel).await,
        bench::NAME if runtime.allow_write() => bench::run(runtime, arguments, cancel).await,
        api::NAME if !runtime.api_urls().is_empty() => api::run(runtime, arguments, cancel).await,
        desktop::FILE | desktop::KEY | desktop::SHELL if runtime.allow_desktop() => {
            desktop::open(runtime, name, arguments)
        }
        space::NAME => space::scan(runtime, arguments, cancel).await,
        search::NAME => search::search(runtime, arguments, cancel).await,
        zip::LIST => zip::list(runtime, arguments, cancel).await,
        zip::TEST => zip::test(runtime, arguments, cancel).await,
        copy::NAME if runtime.allow_write() => copy::copy(runtime, arguments, cancel).await,
        zip::CREATE if runtime.allow_write() => zip::create(runtime, arguments, cancel).await,
        zip::EXTRACT if runtime.allow_write() => zip::extract(runtime, arguments, cancel).await,
        _ => return None,
    })
}

fn tool<Input: JsonSchema + 'static, Output: JsonSchema + 'static>(
    name: &'static str,
    title: &'static str,
    description: &'static str,
    read_only: bool,
) -> Tool {
    Tool::new(name, description, schema_for_type::<Input>())
        .with_title(title)
        .with_output_schema::<Output>()
        .with_annotations(ToolAnnotations::from_raw(
            None,
            Some(read_only),
            (!read_only).then_some(false),
            (!read_only).then_some(true),
            Some(false),
        ))
}

fn input<T: DeserializeOwned>(arguments: Value) -> Result<T, String> {
    serde_json::from_value(arguments).map_err(|error| format!("Invalid tool arguments: {error}"))
}

fn output<T: Serialize>(result: T) -> Result<Value, String> {
    serde_json::to_value(result).map_err(|error| format!("Could not encode tool result: {error}"))
}

fn backend_json<T: DeserializeOwned>(backend: &str, bytes: &[u8]) -> Result<T, String> {
    serde_json::from_slice(bytes).map_err(|error| {
        format!(
            "{backend} returned unexpected JSON {}",
            json_location(&error)
        )
    })
}

// A type error can include the entire offending value from a workspace file.
fn json_location(error: &serde_json::Error) -> String {
    format!("at line {} column {}", error.line(), error.column())
}

fn root_path() -> String {
    ".".to_owned()
}

async fn read_tree(
    runtime: &Runtime,
    path: String,
    cancel: &CancellationToken,
) -> Result<PathBuf, String> {
    let runtime = runtime.clone();
    let cancel = cancel.clone();
    tokio::task::spawn_blocking(move || runtime.read_tree(&path, &cancel))
        .await
        .map_err(|_| "Could not finish validating the workspace tree".to_owned())?
}

fn workspace_path(runtime: &Runtime, absolute: &Path) -> Result<String, String> {
    let path = absolute
        .strip_prefix(runtime.root())
        .map_err(|_| "Result path is outside the configured workspace".to_owned())?;
    if path.as_os_str().is_empty() {
        return Ok(".".to_owned());
    }
    let path = path
        .to_str()
        .ok_or("Result path is not representable as Unicode")?;
    #[cfg(windows)]
    return Ok(path.replace('\\', "/"));
    #[cfg(not(windows))]
    Ok(path.to_owned())
}

fn require_directory(path: &Path) -> Result<(), String> {
    if path.is_dir() {
        Ok(())
    } else {
        Err("Expected a workspace directory".to_owned())
    }
}

fn require_outside_source(workspace: &Path, source: &Path, target: &Path) -> Result<(), String> {
    if !source.is_dir() {
        return Ok(());
    }
    let identify = |path: &Path| {
        same_file::Handle::from_path(path).map_err(|error| {
            format!("Could not compare source and destination directories: {error}")
        })
    };
    let source = identify(source)?;
    // Filesystems can resolve different spellings to the same directory.
    // The staging directory must never become part of the tree being read.
    for ancestor in target
        .ancestors()
        .skip(1)
        .take_while(|ancestor| ancestor.starts_with(workspace))
    {
        if source == identify(ancestor)? {
            return Err("The destination must be outside the source tree".to_owned());
        }
    }
    Ok(())
}

struct StagedOutput {
    _directory: TempDir,
    path: PathBuf,
}

impl StagedOutput {
    fn new(destination: &Path) -> Result<Self, String> {
        // Stage beside the final path so publishing is confined to the same filesystem.
        let parent = destination
            .parent()
            .ok_or("Destination needs a parent directory")?;
        let name = destination
            .file_name()
            .ok_or("Destination needs a file name")?;
        let directory = tempfile::Builder::new()
            .prefix(".mcpwiz-")
            .tempdir_in(parent)
            .map_err(|error| {
                format!("Could not stage output in the destination directory: {error}")
            })?;
        let path = directory.path().join(name);
        Ok(Self {
            _directory: directory,
            path,
        })
    }

    /// A folder has no hard link fallback, so find out before the backend does the work.
    fn require_folder_publication(&self) -> Result<(), String> {
        let staging = self.path.parent().expect("a staged path has a parent");
        let (probe, renamed) = (staging.join("probe"), staging.join("probed"));
        std::fs::create_dir(&probe)
            .and_then(|()| crate::runtime::rename_no_replace(&probe, &renamed))
            .and_then(|()| std::fs::remove_dir(&renamed))
            .map_err(|error| {
                format!(
                    "This filesystem cannot publish a new folder safely. Choose a destination on a local disk. ({error})"
                )
            })
    }

    fn publish(
        &self,
        runtime: &Runtime,
        requested: &str,
        expected: &Path,
        cancel: &CancellationToken,
    ) -> Result<(), String> {
        if cancel.is_cancelled() {
            return Err("Operation cancelled before publishing the destination".to_owned());
        }
        let destination = runtime.new_path(requested)?;
        if destination != expected {
            return Err(
                "The destination resolved to a different directory during the operation".to_owned(),
            );
        }
        runtime.publish_new(&self.path, &destination)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_backend_json_reports_the_location_without_the_value() {
        let message = backend_json::<u32>("Test", br#""private-value""#).unwrap_err();
        assert!(message.contains("Test returned unexpected JSON at line 1 column "));
        assert!(!message.contains("private-value"));
    }

    #[test]
    fn staging_cannot_be_placed_in_the_source_tree() {
        let workspace = tempfile::tempdir().unwrap();
        let source = workspace.path().join("Source");
        let nested = source.join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        assert!(require_outside_source(workspace.path(), &source, &nested.join("out")).is_err());
        assert!(
            require_outside_source(workspace.path(), &source, &workspace.path().join("out"))
                .is_ok()
        );

        let alias = workspace.path().join("source");
        if alias.is_dir() {
            assert!(require_outside_source(workspace.path(), &source, &alias.join("out")).is_err());
        }
    }
}
