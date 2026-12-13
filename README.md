# McpWiz

McpWiz connects the Wiz command-line tools to a local Model Context Protocol (MCP) client. Scan disk usage, find filenames and inspect archives inside a folder you choose. Enable write tools when you want to copy files or pack and unpack archives. Made by [BatchRouter](https://batchrouter.com).

[Website](https://batchrouter.github.io/McpWiz/) · [Downloads](https://github.com/BatchRouter/McpWiz/releases/tag/v0.1.0) · [Client setup](docs/clients.md) · [Tool reference](docs/tools.md)

## Install

Install McpWiz and the Wiz command-line tools you plan to use. For the first search below, install SearchWiz. [Wiz installer catalog](https://batchrouter.github.io/StartWiz/) · [Platform downloads, checksums and backend setup](docs/install.md)

**Windows with Scoop** installs `mcpwiz.exe` for your account. Run this in PowerShell with [Scoop](https://scoop.sh/) installed. The release page also provides portable ZIP downloads.

```powershell
scoop install https://raw.githubusercontent.com/BatchRouter/StartWiz/main/bucket/mcpwiz.json
```

**macOS and Linux** can install the native binary from a POSIX shell with curl, tar and either `shasum` or `sha256sum`. The installer verifies the package checksum and installs the binary for the current user. [Installer checksum instructions](docs/install.md#verify-the-installer)

```sh
installer=$(curl -q -fsSL --proto '=https' --proto-redir '=https' https://github.com/BatchRouter/McpWiz/releases/download/v0.1.0/install.sh) && [ -n "$installer" ] && sh -c "$installer" sh v0.1.0
```

Run `mcpwiz --version` to verify the installation. On macOS and Linux, the default installer location is `~/.local/bin/mcpwiz`.

## Quick start

With SearchWiz and Codex CLI installed, create a sample inside your home directory and register the read-only server. Run these commands in a new demo folder.

```sh
mkdir -p "$HOME/mcpwiz-demo"
touch "$HOME/mcpwiz-demo/meeting-notes.txt"
codex mcp add mcpwiz -- "$(command -v mcpwiz)" --root "$HOME/mcpwiz-demo"
codex mcp list
```

On Windows, use PowerShell.

```powershell
$demo = New-Item -ItemType Directory -Force (Join-Path $env:USERPROFILE 'mcpwiz-demo')
New-Item -ItemType File -Path (Join-Path $demo.FullName 'meeting-notes.txt')
codex mcp add mcpwiz -- (Get-Command mcpwiz).Source --root $demo.FullName
codex mcp list
```

Open a new Codex session, enter `/mcp` to check the connection, and ask “Use McpWiz to find filenames containing `meeting-notes` in the workspace.” The result includes `meeting-notes.txt` as a workspace-relative path. [Claude Desktop, manual configuration and troubleshooting](docs/clients.md)

## Features

| Job | Wiz tool | MCP calls |
| --- | --- | --- |
| Check which native tools are available | McpWiz | `wiz_status` |
| Survey disk usage inside your workspace | SpaceWiz | `spacewiz_scan` |
| Search a folder by filename | SearchWiz | `searchwiz_search` |
| List archive entries and test archive integrity | ZipWiz | `zipwiz_list`, `zipwiz_test` |
| Copy a file or directory to a new path | CopyWiz | `copywiz_copy` |
| Create and extract archives at new paths | ZipWiz | `zipwiz_create`, `zipwiz_extract` |

Point `--root` at an existing workspace. The server exposes read-only tools by default. Launch it with `--allow-write` to expose copy, archive creation and extraction in a trusted workspace. [Tool arguments, format limits and example workflows](docs/tools.md) · [How the local bridge works](docs/design.md)

## Research and benchmarks

The design uses published Wiz CLI interfaces as its reference for scan, search, copy and archive behavior. The verification plan covers MCP startup, the tool inventory, the workspace boundary and operations on small fixture trees and archives. [Design and verification](docs/design.md)

McpWiz publishes functional checks. The Wiz tools have their own performance measurements for their respective workloads. [Suite research and benchmarks](https://batchrouter.github.io/CoreWiz/#research)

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
cargo install --locked --git https://github.com/BatchRouter/McpWiz --tag v0.1.0 mcpwiz
```

The build produces `target/release/mcpwiz` on macOS and Linux and `target/release/mcpwiz.exe` on Windows. The website is static HTML under `site/`. To preview it with Python 3, run `python -m http.server 8000 --directory site` (or `python3` on macOS and Linux) and open `http://localhost:8000`.

## The Wiz family

SpaceWiz surveys disk usage, SearchWiz finds files by name, CopyWiz handles file transfers and ZipWiz manages archives. McpWiz lets a local MCP client call those tools from a configured workspace. StartWiz is the installer catalog. CoreWiz provides shared components and guidance for the suite. [StartWiz](https://batchrouter.github.io/StartWiz/) · [CoreWiz](https://github.com/BatchRouter/CoreWiz) · [BatchRouter](https://batchrouter.com)

## License

McpWiz is licensed under Apache-2.0. Each release package includes `THIRD_PARTY_NOTICES.md` and `RUST-COPYRIGHT.html`. [License](LICENSE)
