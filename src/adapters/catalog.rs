use std::ffi::OsString;

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio_util::sync::CancellationToken;

use super::{input, output};
use crate::runtime::{Backend, Executables, Runtime};

pub(super) const GUIDE: &str = "wiz_guide";
pub(super) const PLAN: &str = "startwiz_plan";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GuideInput {
    /// Public project name, such as HashWiz. See wiz_status for names.
    project: String,
    /// Include the offline EWZ collection snapshot for this project. No download or installation.
    #[serde(default)]
    include_installers: bool,
}

#[derive(Serialize, JsonSchema)]
struct Operation {
    name: String,
    /// True if the operation is built in or its executable was found at startup.
    configured: bool,
}

#[derive(Serialize, JsonSchema)]
pub(crate) struct Project {
    #[serde(skip_serializing_if = "Option::is_none")]
    installers: Option<super::installers::Collection>,
    /// Projects with no native operation use documentation and resource links.
    guide_only: bool,
    /// Tools advertised for this project in this session.
    operations: Vec<Operation>,
    pub(crate) name: &'static str,
    pub(crate) summary: &'static str,
    pub(crate) guide: String,
    pub(crate) website: String,
    repository: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    commands: Option<&'static [&'static str]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    available: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    research: Option<&'static str>,
}

impl Project {
    fn new(name: &'static str, summary: &'static str) -> Self {
        Self {
            name,
            summary,
            guide: format!(
                "https://batchrouter.github.io/DocWiz/{}/",
                name.to_ascii_lowercase()
            ),
            website: format!("https://batchrouter.github.io/{name}/"),
            repository: format!("https://github.com/BatchRouter/{name}"),
            commands: None,
            installers: None,
            guide_only: true,
            operations: Vec::new(),
            available: None,
            research: None,
        }
    }
}

pub(crate) fn catalog(executables: &Executables) -> impl Iterator<Item = Project> + '_ {
    let binaries = Backend::ALL.iter().map(|&backend| {
        let summary = match backend {
            Backend::Exe => "Inspect .ewz or .ewiz metadata with exewiz_inspect. Use exewiz_test to check extraction of all targets without launching the app.",
            Backend::Task => "Use taskwiz_list with --allow-process-list to read a bounded process snapshot.",
            Backend::Space => "Measure a workspace folder with spacewiz_scan.",
            Backend::Search => "Find names with searchwiz_search. Use grepwiz_search for file contents.",
            Backend::Copy => "Compare folders with copywiz_sync_preview. Use copywiz_copy with --allow-write to create a new destination.",
            Backend::Zip => "Inspect archives with zipwiz_list or zipwiz_test. Creating and extracting require --allow-write.",
            Backend::Grep => "Search workspace text with grepwiz_search. Patterns default to literal text.",
            Backend::Hash => "Use hashwiz_hash to compute BLAKE3 or SHA-256 for a list of files.",
            Backend::Watch => "Collect a short window of folder events with watchwiz_watch.",
            Backend::Disk => "Model an image layout with diskwiz_plan. Physical disks remain untouched.",
            Backend::Bench => "Open a saved JSON report with benchwiz_read_report even without a CLI. benchwiz_io needs --allow-write and BenchWiz.",
            Backend::Api => "Use apiwiz_get on a URL configured by the operator with --api-url. No redirects.",
            Backend::Start => "Preview the bundled catalog with startwiz_plan and the legacy standalone startwiz binary. Check the StartWiz website for current downloads.",
            Backend::File => "Open a workspace directory in FileWiz on Windows with filewiz_open and --allow-desktop.",
            Backend::Key => "Open the Windows shortcut editor with keywiz_open and --allow-desktop. Changes are made by the user.",
            Backend::Shell => "Use shellwiz_preview with --allow-desktop on Windows to open a normal preview window.",
        };
        let mut item = Project::new(backend.name(), summary);
        item.commands = Some(backend.aliases());
        item.available = Some(executables.get(backend).is_some());
        item
    });
    let mut core = Project::new(
        "CoreWiz",
        "Shared Rust libraries, contributor instructions and reproducible research.",
    );
    core.research = Some("https://batchrouter.github.io/CoreWiz/#research");
    let mut mcp = Project::new(
        "McpWiz",
        "Run mwz desktop for setup or start the local stdio server with mwz --root.",
    );
    mcp.commands = Some(&["mwz", "mcpwiz"]);
    binaries.chain([
        core,
        Project::new(
            "DesignWiz",
            "Browse the design system, shared components and product marks.",
        ),
        Project::new(
            "DocWiz",
            "Search installation steps, examples and troubleshooting for the whole suite.",
        ),
        mcp,
    ])
}

pub(crate) fn projects(runtime: &Runtime, tools: &[Tool]) -> Map<String, Value> {
    // Derive the per-project view from the same permission-filtered list as tools/list.
    catalog(runtime.executables())
        .map(|mut p| {
            let id = p.name.to_ascii_lowercase();
            p.guide_only = p.commands.is_none();
            let prefix = if id == "mcpwiz" { "wiz" } else { id.as_str() };
            for tool in tools {
                if tool
                    .name
                    .split_once('_')
                    .is_some_and(|(owner, _)| owner == prefix)
                {
                    p.operations.push(Operation {
                        name: tool.name.to_string(),
                        configured: matches!(
                            tool.name.as_ref(),
                            super::report::NAME | super::copy::PREVIEW
                        ) || id == "mcpwiz"
                            || p.available == Some(true),
                    });
                }
            }
            (id, json!(p))
        })
        .collect()
}

pub(super) fn guide_tool() -> Tool {
    super::tool::<GuideInput, Project>(
        GUIDE,
        "Find a Wiz guide",
        "Look up a Wiz project locally. Return usage guidance and official links. Set include_installers for versioned EWZ filenames, checksums and targets. Review candidates are distinct from published setups.",
        true,
    )
}

pub(super) fn guide(projects: &Map<String, Value>, arguments: Value) -> Result<Value, String> {
    let GuideInput {
        project,
        include_installers,
    } = input(arguments)?;
    let mut guide = projects
        .get(&project.trim().to_ascii_lowercase())
        .cloned()
        .ok_or("Unknown project. Use wiz_status for the public Wiz names.")?;
    if include_installers {
        let name = guide["name"].as_str().ok_or("Missing project name")?;
        guide["installers"] = output(super::installers::for_project(name)?)?;
    }
    Ok(guide)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PlanInput {
    /// Product names. Leave empty to preview all compatible products.
    #[serde(default)]
    #[schemars(length(max = 14))]
    tools: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct PlanResult {
    plan: String,
}

pub(super) fn plan_tool() -> Tool {
    super::tool::<PlanInput, PlanResult>(
        PLAN,
        "Preview Wiz installation",
        "Preview compatible tool versions and installation actions with the legacy standalone StartWiz picker. Never installs applications.",
        true,
    )
}

pub(super) async fn plan(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let PlanInput { tools } = input(arguments)?;
    if tools.len() > 14 {
        return Err("Use at most 14 product names.".into());
    }
    let mut args = vec![OsString::from("--dry-run")];
    for name in tools {
        let project = Backend::ALL
            .iter()
            .copied()
            .filter(|&backend| !matches!(backend, Backend::Start | Backend::Task | Backend::Exe))
            .map(Backend::name)
            .chain(["McpWiz"])
            .find(|product| product.eq_ignore_ascii_case(&name))
            .ok_or("Use an installable Wiz product name from the StartWiz catalog.")?;
        args.push(project.into());
    }
    let response = runtime.run(Backend::Start, &args, cancel).await?;
    let plan = String::from_utf8(response.stdout).map_err(|_| "StartWiz returned invalid text.")?;
    output(PlanResult { plan })
}
