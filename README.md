<p align="center"><img src=".github/wiz-mark.svg" width="96" height="96" alt=""></p>
<h1 align="center">McpWiz</h1>
<p align="center">Bring the Wiz tools into your local MCP client. Find the right command, inspect files, plan changes and choose which actions to enable.</p>

## Install

**[Download the universal installer for McpWiz (.ewz)](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/McpWiz-Setup.ewz)**

Windows, macOS and Linux, on x64 and ARM64.

Open the file with [ExeWiz](https://batchrouter.github.io/ExeWiz/). Choose Install to add McpWiz desktop setup. For an MCP client that starts the server from your PATH, install the standalone command below. [Installer SHA-256 checksums](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/SHA256SUMS)

These instructions cover 0.5.4. If that version is not out yet, use the [latest public downloads](https://github.com/BatchRouter/McpWiz/releases/latest).

| System | Installer | Without installing |
| --- | --- | --- |
| Every system, with [ExeWiz](https://github.com/BatchRouter/ExeWiz) | [McpWiz-Setup.ewz](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/McpWiz-Setup.ewz) |  |
| Windows x64 | [Setup](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-windows-x64-setup.exe) | [ZIP](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-0.5.4-x86_64-pc-windows-msvc.zip) |
| Windows ARM64 | [Setup](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-windows-arm64-setup.exe) | [ZIP](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-0.5.4-aarch64-pc-windows-msvc.zip) |
| macOS 11 or later | [Disk image](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-macos-universal.dmg), [Package](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-macos-universal.pkg) | [Apple silicon](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-0.5.4-aarch64-apple-darwin.tar.gz), [Intel](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-0.5.4-x86_64-apple-darwin.tar.gz) |
| Linux x64 | [DEB](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-linux-x64.deb), [RPM](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-linux-x64.rpm) | [AppImage](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-linux-x64.AppImage), [tar.gz](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-0.5.4-x86_64-unknown-linux-gnu.tar.gz) |
| Linux ARM64 | [DEB](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-linux-arm64.deb), [RPM](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-linux-arm64.rpm) | [AppImage](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-linux-arm64.AppImage), [tar.gz](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-0.5.4-aarch64-unknown-linux-gnu.tar.gz) |
| AI clients that open MCP bundles | [mcpwiz-0.5.4.mcpb](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-0.5.4.mcpb) |  |

The setup, DEB, RPM and macOS package put `mwz` and `mcpwiz` on your PATH and add McpWiz to the app menu. The programs are not signed by Microsoft or Apple, so your system can warn when you open one.

---

**Windows, in a terminal.** Run this in PowerShell with [Scoop](https://scoop.sh/) installed. McpWiz installs `mwz.exe` and the compatibility command `mcpwiz.exe`.

```powershell
scoop install https://raw.githubusercontent.com/BatchRouter/StartWiz/main/bucket/mcpwiz.json
```

Without Scoop, [install.ps1](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/install.ps1) checks the ZIP and installs it for your account. [Install and verify on Windows](docs/install.md#windows)

**macOS 11+ and Linux with glibc 2.35+, in a terminal.** Run the installer from a POSIX shell with curl, tar and either `shasum` or `sha256sum`. It selects the native build and verifies its package checksum. [Installer checksum instructions](docs/install.md#verify-the-installer)

```sh
installer=$(curl -q -fsSL --proto '=https' --proto-redir '=https' https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/install.sh) && [ -n "$installer" ] && sh -c "$installer" sh v0.5.4
```

Run `mwz --version` to check the installation. If the shell cannot find it on macOS or Linux, run `"${XDG_BIN_HOME:-$HOME/.local/bin}/mwz" --version` and add that bin directory to your PATH before the quick start.

Install the Wiz command-line tools you plan to call, starting with SearchWiz for the example below. If StoreWiz is on your PATH, run `storewiz --terminal` to choose tools. On Windows, use the [PowerShell command for the StoreWiz terminal picker](https://github.com/BatchRouter/StoreWiz#terminal-picker) to keep the prompts in your terminal. [Platform downloads, checksums and backend setup](docs/install.md)

[Website](https://batchrouter.github.io/McpWiz/) · [Downloads](https://github.com/BatchRouter/McpWiz/releases) · [Docs](https://batchrouter.github.io/DocWiz/mcpwiz/) · [Contribute](CONTRIBUTING.md)

![McpWiz calls searchwiz_search in a read-only session and returns notes/meeting-notes.txt.](docs/media/readme.png)

In the generated workspace below, a read-only McpWiz 0.1.0 session calls SearchWiz 0.3.1 with the query `meeting-notes` and finds `notes/meeting-notes.txt`.

## Quick start

Run `mwz desktop` and select the folder you want an MCP client to use. Check **Backends** to see which Wiz commands McpWiz found. In **Setup**, keep the read-only defaults, choose Codex or Claude Desktop, then click **Generate config** and **Copy configuration**. Add the entry to your client's configuration and restart it. [Client setup](docs/clients.md)

Install SearchWiz and Codex CLI for this example. Create a demo workspace inside your home directory and register the local server with read-only tools.

```sh
mkdir -p "$HOME/mcpwiz-demo/notes"
touch "$HOME/mcpwiz-demo/notes/meeting-notes.txt"
codex mcp add mcpwiz -- "$(command -v mwz)" --root "$HOME/mcpwiz-demo"
codex mcp list
```

On Windows, use PowerShell.

```powershell
$demo = Join-Path $env:USERPROFILE 'mcpwiz-demo'
$notes = New-Item -ItemType Directory -Force (Join-Path $demo 'notes')
New-Item -ItemType File -Path (Join-Path $notes.FullName 'meeting-notes.txt')
codex mcp add mcpwiz -- (Get-Command mwz).Source --root $demo
codex mcp list
```

**Claude Desktop.** Download `mcpwiz-0.5.4.mcpb` from the [release](https://github.com/BatchRouter/McpWiz/releases/tag/v0.5.4), double-click it and choose your workspace folder. [Install the MCP Bundle](docs/clients.md#install-the-mcp-bundle)

Open a new Codex session and enter `/mcp` to check the connection. Ask “Use McpWiz to find filenames containing `meeting-notes` in the workspace.” The result includes `notes/meeting-notes.txt` as a workspace-relative path. You can also ask McpWiz which Wiz project matches a task and where to find its documentation. [Claude Desktop, manual configuration and troubleshooting](docs/clients.md)

## Features

McpWiz outlines settings groups by default. To hide them in McpWiz and other compatible Wiz apps, turn off **Show settings borders** in [ShellWiz](https://batchrouter.github.io/ShellWiz/) under **Themes**.

| Job | MCP calls |
| --- | --- |
| Find tool documentation or a compatible install plan | `wiz_guide`, `startwiz_plan` |
| Find backends and survey disk usage | `wiz_status`, `spacewiz_scan` |
| Search names or contents, hash files and watch for changes | `searchwiz_search`, `grepwiz_search`, `hashwiz_hash`, `watchwiz_watch` |
| Compare directories, check archives and plan a disk image | `copywiz_sync_preview`, `zipwiz_list`, `zipwiz_test`, `diskwiz_plan` |
| Read a saved benchmark report | `benchwiz_read_report` |
| Verify an EWZ file and check every target without running it | `exewiz_inspect`, `exewiz_test` |
| Read a process snapshot with permission | `taskwiz_list` |

Use `mwz --root <directory>` or the compatible `mcpwiz --root <directory>` to start the same local stdio server. McpWiz passes validated paths to the installed Wiz executables and returns results through the client. Use `wiz_status` to see which executables it found. `wiz_guide` covers 20 Wiz projects, including ExeWiz and its `ewiz` command, and works without installing each backend. `startwiz_plan` requires the separate legacy StartWiz CLI and previews its bundled catalog. Check the web directory for current releases.

`wiz_status` lists the operations each project exposes with your current permissions. Use `exewiz_inspect` to verify a package and `exewiz_test` to extract every target in temporary storage. Neither command launches the app.

For a specific version, send `{"project":"GrepWiz","include_installers":true}` to `wiz_guide`. The [installer inventory](docs/tools.md#look-up-an-ewz-installer) includes target systems, filenames, checksums and original release links. The lookup runs offline.

To share process names and resource use across the computer, enable `--allow-process-list` and call `taskwiz_list`.

File tools are read-only by default. Add `--allow-write` for copies and archives at new destinations or to run a temporary-file I/O benchmark. Add `--api-url` for each exact URL you want to make available to the GET tool. Windows operators can add `--allow-desktop` to open FileWiz, KeyWiz and the ShellWiz preview for ordinary desktop interaction. [Tool arguments and examples](docs/tools.md) · [Workspace, network and desktop limits](docs/design.md)

## Research and benchmarks

The stdio tests use the MCP Python SDK and checksum-pinned Wiz packages. Generated fixtures check exact outputs and workspace boundaries, including files and archive bytes, read-only discovery and missing backends. [Run the stdio integration tests](tests/e2e/README.md) · [Design and verification](docs/design.md)

The published McpWiz evidence covers functional checks. For transfer speed and compression measurements, see the studies for the underlying Wiz tools. [Suite research and benchmarks](https://batchrouter.github.io/CoreWiz/#research)

## Build from source

Use Rust and Cargo 1.92 or newer. Install the native linker for your target through the MSVC C++ build tools on Windows, Xcode Command Line Tools on macOS, or your distribution's C toolchain on Linux. On Linux, install the OpenGL, X11, Wayland and xkbcommon development libraries. [BuildWiz](https://github.com/BatchRouter/BuildWiz/blob/main/scripts/app.py) lists the Ubuntu packages as `LINUX_BUILD`. From a checkout run the release build and the test suite.

```sh
git clone https://github.com/BatchRouter/McpWiz
cd McpWiz
cargo build --locked --release
cargo test --locked --all-targets
```

To build and install the tagged release in one command, run this in PowerShell or a POSIX shell.

```sh
cargo install --locked --git https://github.com/BatchRouter/McpWiz --tag v0.5.4 mcpwiz
```

The build produces `mwz` and `mcpwiz` under `target/release`, with the `.exe` extension on Windows. Use `cargo build --locked --release --no-default-features` for a stdio-only build. The website is static HTML under `site/`. To preview it with Python 3, run `python -m http.server 8000 --directory site` (or `python3` on macOS and Linux) and open `http://localhost:8000`.

To see changes in the window while you write them, use [live mode](https://github.com/BatchRouter/CoreWiz/blob/dev/AI/instructions/live.md) from CoreWiz.

## The Wiz family

Find backend downloads in StartWiz and compare the tools in DocWiz. CoreWiz publishes shared code and research. [StartWiz](https://batchrouter.github.io/StartWiz/) · [DocWiz](https://batchrouter.github.io/DocWiz/) · [CoreWiz](https://batchrouter.github.io/CoreWiz/) · [Made by BatchRouter](https://batchrouter.com/)

## License

<!-- MCP Registry ownership marker -->
mcp-name: io.github.BatchRouter/mcpwiz

McpWiz is licensed under Apache-2.0. Each release package includes `THIRD-PARTY-NOTICES.txt` and `RUST-COPYRIGHT.html`. [License](LICENSE)
