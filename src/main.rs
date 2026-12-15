mod adapters;
mod runtime;
mod server;

use std::{path::PathBuf, process::ExitCode, time::Duration};

use clap::Parser;
use rmcp::{ServiceExt, transport::async_rw::AsyncRwTransport};

use crate::{runtime::Runtime, server::McpWiz};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Existing workspace directory. Tool paths are relative to this directory.
    #[arg(long, value_name = "DIRECTORY")]
    root: PathBuf,

    /// Allow new workspace outputs and a bounded temporary disk benchmark.
    /// `--allow-write=false` keeps the read-only default for launchers that always pass a value.
    #[arg(
        long,
        value_name = "BOOL",
        num_args = 0..=1,
        require_equals = true,
        default_value_t = false,
        default_missing_value = "true",
        action = clap::ArgAction::Set
    )]
    allow_write: bool,

    /// Time limit per backend process or recursive input check (1–3,600).
    #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u64).range(1..=3600))]
    timeout_seconds: u64,

    /// Maximum entries checked per recursive input (1–20,000,000).
    #[arg(long, default_value_t = 500_000, value_parser = clap::value_parser!(u32).range(1..=20_000_000))]
    max_tree_entries: u32,

    #[command(flatten)]
    backends: runtime::Backends,

    /// Allow a GET to this exact public or trusted non-secret URL. Repeat for more URLs.
    #[arg(long = "api-url", value_name = "URL")]
    api_urls: Vec<String>,

    /// Allow Windows app windows for the user, outside the server's workspace controls.
    #[arg(long)]
    allow_desktop: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = run(cli);
    if let Err(message) = result {
        eprintln!("mcpwiz: {message}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run(cli: Cli) -> Result<(), String> {
    for url in &cli.api_urls {
        adapters::validate_url(url)?;
    }
    if cli.allow_desktop && !cfg!(windows) {
        return Err("--allow-desktop requires Windows.".to_owned());
    }
    let mut workspace = Runtime::new(
        &cli.root,
        cli.allow_write,
        cli.backends,
        Duration::from_secs(cli.timeout_seconds),
        cli.max_tree_entries,
    )?;
    workspace.set_permissions(cli.api_urls, cli.allow_desktop);
    let executor = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    let result = executor.block_on(async {
        let (reader, writer) = rmcp::transport::stdio_pipes();
        let transport = AsyncRwTransport::new(reader, writer).with_max_line_length(64 * 1024);
        McpWiz::new(workspace)
            .serve(transport)
            .await
            .map_err(|error| error.to_string())?
            .waiting()
            .await
            .map_err(|error| error.to_string())?;
        Ok(())
    });
    // On Windows and macOS Tokio may still have a thread blocked in stdin.
    executor.shutdown_timeout(Duration::from_secs(2));
    result
}
