mod adapters;
#[cfg(feature = "desktop")]
mod desktop;
mod runtime;
mod server;

use std::{
    env,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use rmcp::{ServiceExt, transport::async_rw::AsyncRwTransport};

use crate::{runtime::Runtime, server::McpWiz};

#[derive(Parser)]
#[command(
    version,
    about = "Run the local Wiz MCP server over stdio or open desktop setup.",
    args_conflicts_with_subcommands = true,
    subcommand_negates_reqs = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Action>,

    /// Existing workspace directory. Tool paths are relative to this directory.
    #[arg(long, value_name = "DIRECTORY", required = true)]
    root: Option<PathBuf>,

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
    #[arg(long, default_value_t = DEFAULT_TIMEOUT_SECONDS, value_parser = clap::value_parser!(u64).range(1..=3600))]
    timeout_seconds: u64,

    /// Maximum entries checked per recursive input (1–20,000,000).
    #[arg(long, default_value_t = DEFAULT_TREE_ENTRIES, value_parser = clap::value_parser!(u32).range(1..=20_000_000))]
    max_tree_entries: u32,

    #[command(flatten)]
    backends: runtime::Backends,

    /// Allow a GET to this exact public or trusted non-secret URL. Repeat for more URLs.
    #[arg(long = "api-url", value_name = "URL")]
    api_urls: Vec<String>,

    /// Allow Windows app windows for the user, outside the server's workspace controls.
    #[arg(long)]
    allow_desktop: bool,

    /// Allow TaskWiz to list process names and resource use outside the workspace.
    #[arg(long)]
    allow_process_list: bool,
}

const DEFAULT_TIMEOUT_SECONDS: u64 = 60;
const DEFAULT_TREE_ENTRIES: u32 = 500_000;

#[derive(Subcommand)]
enum Action {
    /// Open desktop setup and see which Wiz tools are installed.
    Desktop {
        /// Preselect an existing workspace directory.
        #[arg(long, value_name = "DIRECTORY")]
        root: Option<PathBuf>,
    },
}

pub fn main_entry() -> ExitCode {
    let mut args = env::args_os();
    let executable = args.next().unwrap_or_default();
    let path = Path::new(&executable);
    let name = match path.file_stem() {
        Some(stem) if stem.eq_ignore_ascii_case("mwz") || stem.eq_ignore_ascii_case("ewz-cli") => {
            "mwz"
        }
        _ => "mcpwiz",
    };
    let result = if desktop_launcher(path, args.next().is_some()) {
        launch_desktop(None)
    } else {
        let mut command = Cli::command().name(name).bin_name(name);
        let matches = command.clone().get_matches();
        let cli = Cli::from_arg_matches(&matches)
            .unwrap_or_else(|error| error.format(&mut command).exit());
        match cli.command {
            Some(Action::Desktop { root }) => launch_desktop(root),
            None => run(cli),
        }
    };
    if let Err(message) = result {
        eprintln!("{name}: {message}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn desktop_launcher(path: &Path, has_arguments: bool) -> bool {
    const FILE_NAME: &str = if cfg!(windows) {
        "mcpwiz-desktop.exe"
    } else {
        "mcpwiz-desktop"
    };
    !has_arguments
        && path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(FILE_NAME))
}

#[cfg(feature = "desktop")]
fn launch_desktop(root: Option<PathBuf>) -> Result<(), String> {
    desktop::run(root)
}

#[cfg(not(feature = "desktop"))]
fn launch_desktop(_root: Option<PathBuf>) -> Result<(), String> {
    Err("This build omits desktop support. Install the standard McpWiz package.".to_owned())
}

fn validate_permissions(api_urls: &[String], allow_desktop: bool) -> Result<(), String> {
    for url in api_urls {
        adapters::validate_url(url)?;
    }
    if allow_desktop && !cfg!(windows) {
        return Err("--allow-desktop requires Windows.".to_owned());
    }
    Ok(())
}

fn run(cli: Cli) -> Result<(), String> {
    validate_permissions(&cli.api_urls, cli.allow_desktop)?;
    let mut workspace = Runtime::new(
        cli.root.as_deref().ok_or("--root is required.")?,
        cli.allow_write,
        cli.backends,
        Duration::from_secs(cli.timeout_seconds),
        cli.max_tree_entries,
    )?;
    workspace.allow_process_list = cli.allow_process_list;
    workspace.set_permissions(cli.api_urls, cli.allow_desktop);
    let executor = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    let serve = async {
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
    };
    let result = executor.block_on(async {
        tokio::select! {
            biased;
            () = stop_signal() => Ok(()),
            result = serve => result,
        }
    });
    // This also ends a call that a signal interrupted, with its backend and staging folder.
    // On Windows and macOS Tokio may still have a thread blocked in stdin.
    executor.shutdown_timeout(Duration::from_secs(2));
    result
}

/// Waits for a signal whose default action would kill McpWiz before it can clean up.
#[cfg(unix)]
async fn stop_signal() {
    use tokio::signal::unix::{SignalKind, signal};

    let (Ok(mut interrupt), Ok(mut terminate), Ok(mut hangup)) = (
        signal(SignalKind::interrupt()),
        signal(SignalKind::terminate()),
        signal(SignalKind::hangup()),
    ) else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = interrupt.recv() => (),
        _ = terminate.recv() => (),
        _ = hangup.recv() => (),
    }
}

/// On Windows the job object ends the backends.
#[cfg(not(unix))]
async fn stop_signal() {
    std::future::pending().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_desktop_launcher_only_dispatches_a_bare_exact_filename() {
        let desktop = format!("MCPWIZ-DESKTOP{}", env::consts::EXE_SUFFIX);
        assert!(desktop_launcher(
            Path::new("app").join(&desktop).as_path(),
            false
        ));
        assert!(!desktop_launcher(Path::new(&desktop), true));
        for name in [
            "mwz",
            "mcpwiz",
            "mcpwiz-desktop-backup",
            "mcpwiz-desktop.log",
        ] {
            let file = format!("{name}{}", env::consts::EXE_SUFFIX);
            assert!(!desktop_launcher(Path::new(&file), false), "{file}");
        }
    }

    #[test]
    fn desktop_setup_and_stdio_options_have_separate_parsers() {
        let desktop = Cli::try_parse_from(["mwz", "desktop", "--root", "test folder"]).unwrap();
        assert!(
            matches!(desktop.command, Some(Action::Desktop { root: Some(path) }) if path == Path::new("test folder"))
        );
        assert!(Cli::try_parse_from(["mwz", "desktop"]).is_ok());
        assert!(Cli::try_parse_from(["mwz", "--allow-write", "desktop"]).is_err());
        assert!(Cli::try_parse_from(["mwz"]).is_err());
        let server =
            Cli::try_parse_from(["mwz", "--root", "test folder", "--allow-write=false"]).unwrap();
        assert!(server.command.is_none());
        assert!(!server.allow_write);
    }
}
