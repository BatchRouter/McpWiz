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

    /// Expose tools that create new workspace files and directories.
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

    /// Absolute path to a trusted SpaceWiz scan executable.
    #[arg(long, value_name = "PATH")]
    spacewiz: Option<PathBuf>,

    /// Absolute path to a trusted SearchWiz CLI executable.
    #[arg(long, value_name = "PATH")]
    searchwiz: Option<PathBuf>,

    /// Absolute path to a trusted CopyWiz CLI executable.
    #[arg(long, value_name = "PATH")]
    copywiz: Option<PathBuf>,

    /// Absolute path to a trusted ZipWiz CLI executable.
    #[arg(long, value_name = "PATH")]
    zipwiz: Option<PathBuf>,

    /// Absolute path to a trusted GrepWiz executable.
    #[arg(long, value_name = "PATH")]
    grepwiz: Option<PathBuf>,

    /// Absolute path to a trusted HashWiz executable.
    #[arg(long, value_name = "PATH")]
    hashwiz: Option<PathBuf>,

    /// Absolute path to a trusted WatchWiz executable.
    #[arg(long, value_name = "PATH")]
    watchwiz: Option<PathBuf>,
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
    let workspace = Runtime::new(
        &cli.root,
        cli.allow_write,
        [
            cli.spacewiz,
            cli.searchwiz,
            cli.copywiz,
            cli.zipwiz,
            cli.grepwiz,
            cli.hashwiz,
            cli.watchwiz,
        ],
        Duration::from_secs(cli.timeout_seconds),
        cli.max_tree_entries,
    )?;
    let executor = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    let result = executor.block_on(async {
        let (reader, writer) = rmcp::transport::stdio_pipes();
        let transport = AsyncRwTransport::new(reader, writer).with_max_line_length(64 * 1024);
        McpWiz::new(workspace)
            .await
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
