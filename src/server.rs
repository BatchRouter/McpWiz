use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    handler::server::common::schema_for_type,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
        ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
        ToolAnnotations,
    },
    service::RequestContext,
};
use schemars::JsonSchema;
use serde_json::{Map, Value, json};
use tokio::sync::Semaphore;

use crate::{
    adapters,
    runtime::{Backend, Runtime},
};

const STATUS: &str = "wiz_status";

#[derive(JsonSchema)]
#[serde(deny_unknown_fields)]
struct StatusArguments {}

pub(crate) struct McpWiz {
    runtime: Runtime,
    tools: Vec<Tool>,
    active_call: Semaphore,
    copy_sync_preview: bool,
}

impl McpWiz {
    pub(crate) async fn new(runtime: Runtime) -> Self {
        let copy_sync_preview = runtime.supports_copy_sync_preview().await;
        let mut tools = vec![
            Tool::new(
                STATUS,
                "Check McpWiz capabilities and find official installation, catalog, and research links.",
                schema_for_type::<StatusArguments>(),
            )
            .with_annotations(ToolAnnotations::new().read_only(true).open_world(false)),
        ];
        tools.extend(adapters::tools(&runtime, copy_sync_preview));
        Self {
            runtime,
            tools,
            active_call: Semaphore::new(1),
            copy_sync_preview,
        }
    }

    fn status(&self) -> CallToolResult {
        let mut projects = Map::new();
        for backend in Backend::ALL {
            let name = backend.name();
            projects.insert(
                backend.id().into(),
                json!({
                    "name": name,
                    "available": self.runtime.available(backend),
                    "commands": backend.aliases(),
                    "override_flag": format!("--{}", backend.id()),
                    "website": format!("https://batchrouter.github.io/{name}/"),
                    "repository": format!("https://github.com/BatchRouter/{name}"),
                }),
            );
        }
        projects["copywiz"]["sync_preview"] = json!(self.copy_sync_preview);
        projects.insert(
            "benchwiz".into(),
            json!({
                "name": "BenchWiz",
                "read_report": true,
                "role": "Saved benchmark reports",
                "repository": "https://github.com/BatchRouter/BenchWiz",
            }),
        );
        projects.insert(
            "startwiz".into(),
            json!({
                "name": "StartWiz",
                "role": "Installer catalog",
                "website": "https://batchrouter.github.io/StartWiz/",
                "repository": "https://github.com/BatchRouter/StartWiz",
            }),
        );
        projects.insert(
            "corewiz".into(),
            json!({
                "name": "CoreWiz",
                "role": "Shared library and research",
                "website": "https://batchrouter.github.io/CoreWiz/",
                "repository": "https://github.com/BatchRouter/CoreWiz",
                "research": "https://batchrouter.github.io/CoreWiz/#research",
            }),
        );
        CallToolResult::structured(json!({
            "allow_write": self.runtime.allow_write(),
            "projects": projects,
        }))
    }
}

impl ServerHandler for McpWiz {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(
                Implementation::new("mcpwiz", env!("CARGO_PKG_VERSION"))
                    .with_title("McpWiz")
                    .with_website_url(env!("CARGO_PKG_HOMEPAGE")),
            )
            .with_instructions(
                "Use workspace-relative paths. Call wiz_status to check which Wiz backends are available. New outputs require a server started with --allow-write.",
            )
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        if request.is_some_and(|request| request.cursor.is_some()) {
            return Err(ErrorData::invalid_params("Invalid tools/list cursor", None));
        }
        Ok(ListToolsResult::with_all_items(self.tools.clone()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let name = request.name.as_ref();
        if name == STATUS {
            if request
                .arguments
                .is_some_and(|arguments| !arguments.is_empty())
            {
                return Ok(CallToolResult::error(vec![ContentBlock::text(
                    "wiz_status takes no arguments.",
                )])
                .into());
            }
            return Ok(self.status().into());
        }
        if !self.tools.iter().any(|tool| tool.name == name) {
            return Err(ErrorData::invalid_params(
                format!("Unknown tool: {name}"),
                None,
            ));
        }
        let Ok(_permit) = self.active_call.try_acquire() else {
            return Ok(CallToolResult::error(vec![ContentBlock::text(
                "Another tool call is in progress. Wait for it to finish before retrying.",
            )])
            .into());
        };
        let arguments = Value::Object(request.arguments.unwrap_or_default());
        match adapters::call(&self.runtime, name, arguments, context.ct).await {
            Some(Ok(value)) => Ok(CallToolResult::structured(value).into()),
            Some(Err(message)) => {
                Ok(CallToolResult::error(vec![ContentBlock::text(message)]).into())
            }
            None => Err(ErrorData::internal_error("Tool handler unavailable", None)),
        }
    }
}
