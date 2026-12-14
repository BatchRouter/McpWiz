# McpWiz

Search filenames, scan disk usage and inspect archives from your local Model Context Protocol (MCP) client, inside a workspace you choose. McpWiz is made by [BatchRouter](https://batchrouter.com).

[Install](#install) · [Website](https://batchrouter.github.io/McpWiz/) · [Downloads](https://github.com/BatchRouter/McpWiz/releases/tag/v0.1.1) · [Client setup](docs/clients.md) · [Wiz suite](https://batchrouter.github.io/StartWiz/)

![McpWiz calls searchwiz_search in a read-only session and returns notes/meeting-notes.txt.](docs/media/readme.png)

In the generated workspace below, a read-only McpWiz 0.1.0 session calls SearchWiz 0.3.1 with the query `meeting-notes` and finds `notes/meeting-notes.txt`.

## Install

Install McpWiz and the Wiz command-line tools you plan to use. For the first search below, install SearchWiz. [Wiz installer catalog](https://batchrouter.github.io/StartWiz/) · [Platform downloads, checksums and backend setup](docs/install.md)

**Windows x64 and ARM64.** Run this in PowerShell with [Scoop](https://scoop.sh/) installed. It installs `mcpwiz.exe` for your account.

```powershell
scoop install https://raw.githubusercontent.com/BatchRouter/StartWiz/main/bucket/mcpwiz.json
```

The release also provides portable Windows ZIPs. [Download and verify the Windows archives](docs/install.md#windows) The Windows executables are unsigned, so SmartScreen may show a prompt when you run a downloaded file.

**macOS 12+ on Apple Silicon or Intel and Linux x64 and ARM64 with glibc 2.35+.** Run the installer from a POSIX shell with curl, tar and either `shasum` or `sha256sum`. It selects the native build and verifies its package checksum. [Installer checksum instructions](docs/install.md#verify-the-installer)

```sh
installer=$(curl -q -fsSL --proto '=https' --proto-redir '=https' https://github.com/BatchRouter/McpWiz/releases/download/v0.1.1/install.sh) && [ -n "$installer" ] && sh -c "$installer" sh v0.1.1
```

Run `mcpwiz --version` to check the installation. If the shell cannot find it on macOS or Linux, run `"${XDG_BIN_HOME:-$HOME/.local/bin}/mcpwiz" --version` and add that bin directory to your PATH before the quick start.

## Quick start

Install SearchWiz and Codex CLI for this example. Create a demo workspace inside your home directory and register the local server with read-only tools.

```sh
mkdir -p "$HOME/mcpwiz-demo/notes"
touch "$HOME/mcpwiz-demo/notes/meeting-notes.txt"
codex mcp add mcpwiz -- "$(command -v mcpwiz)" --root "$HOME/mcpwiz-demo"
codex mcp list
```

On Windows, use PowerShell.

```powershell
$demo = Join-Path $env:USERPROFILE 'mcpwiz-demo'
$notes = New-Item -ItemType Directory -Force (Join-Path $demo 'notes')
New-Item -ItemType File -Path (Join-Path $notes.FullName 'meeting-notes.txt')
codex mcp add mcpwiz -- (Get-Command mcpwiz).Source --root $demo
codex mcp list
```

**Claude Desktop.** Download `mcpwiz-0.1.1.mcpb` from the [release](https://github.com/BatchRouter/McpWiz/releases/tag/v0.1.1), double-click it and choose your workspace folder. [Install the MCP Bundle](docs/clients.md#install-the-mcp-bundle)

Open a new Codex session, enter `/mcp` to check the connection, and ask “Use McpWiz to find filenames containing `meeting-notes` in the workspace.” The result includes `notes/meeting-notes.txt` as a workspace-relative path. [Claude Desktop, manual configuration and troubleshooting](docs/clients.md)

## Features

| Job | Wiz tool | MCP calls |
| --- | --- | --- |
| Check which native tools are available | McpWiz | `wiz_status` |
| Survey disk usage inside your workspace | SpaceWiz | `spacewiz_scan` |
| Search a folder by filename | SearchWiz | `searchwiz_search` |
| List archive entries and test archive integrity | ZipWiz | `zipwiz_list`, `zipwiz_test` |
| Copy a file or directory to a new path | CopyWiz | `copywiz_copy` |
| Create and extract archives at new paths | ZipWiz | `zipwiz_create`, `zipwiz_extract` |

Point `--root` at an existing workspace. McpWiz starts locally, passes validated paths to the installed Wiz executables and returns results through the client. Use `wiz_status` to see which executables it found. Search builds a temporary index for the requested subtree.

The server exposes read-only tools by default. Launch with `--allow-write` in a trusted workspace to expose copy, archive creation and extraction. Write tools require new destination paths. [Tool arguments, format limits and example workflows](docs/tools.md) · [Workspace model and operation limits](docs/design.md)

## Research and benchmarks

The design uses published Wiz CLI interfaces for scan, search, copy and archive behavior. The stdio test connects through the MCP Python SDK, verifies pinned release packages and checks generated fixtures against expected scan totals, matching paths and restored bytes. It also checks read-only discovery, missing backends and refusals outside the workspace. [Run the stdio integration tests](tests/e2e/README.md) · [Design and verification](docs/design.md)

The published McpWiz evidence covers functional checks. For transfer speed and compression measurements, see the studies for the underlying Wiz tools. [Suite research and benchmarks](https://batchrouter.github.io/CoreWiz/#research)

## Build from source

Use Rust and Cargo 1.88 or newer. Install the native linker for your target through the MSVC C++ build tools on Windows, Xcode Command Line Tools on macOS, or your distribution's C toolchain on Linux. From a checkout run the release build and the test suite.

```sh
git clone https://github.com/BatchRouter/McpWiz
cd McpWiz
cargo build --locked --release
cargo test --locked --all-targets
```

To build and install the tagged release in one command, run this in PowerShell or a POSIX shell.

```sh
cargo install --locked --git https://github.com/BatchRouter/McpWiz --tag v0.1.1 mcpwiz
```

The build produces `target/release/mcpwiz` on macOS and Linux and `target/release/mcpwiz.exe` on Windows. The website is static HTML under `site/`. To preview it with Python 3, run `python -m http.server 8000 --directory site` (or `python3` on macOS and Linux) and open `http://localhost:8000`.

## The Wiz family

[SpaceWiz](https://batchrouter.github.io/SpaceWiz/) surveys disk usage, [SearchWiz](https://batchrouter.github.io/SearchWiz/) finds files by name, [CopyWiz](https://batchrouter.github.io/CopyWiz/) handles file transfers and [ZipWiz](https://batchrouter.github.io/ZipWiz/) manages archives. McpWiz lets a local MCP client call those tools from a configured workspace.

[StartWiz](https://batchrouter.github.io/StartWiz/) is the installer catalog. [CoreWiz](https://batchrouter.github.io/CoreWiz/) publishes shared code, documentation and research.

## License

<!-- MCP Registry ownership marker -->
mcp-name: io.github.BatchRouter/mcpwiz

McpWiz is licensed under Apache-2.0. Each release package includes `THIRD_PARTY_NOTICES.md` and `RUST-COPYRIGHT.html`. [License](LICENSE)
