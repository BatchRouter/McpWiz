# Install McpWiz

McpWiz runs on Windows, macOS and Linux on x64 and ARM64. Install it on the machine that runs your MCP client. Install the Wiz backend binaries you plan to use on the same machine. [v0.1.1 downloads and SHA-256 manifest](https://github.com/BatchRouter/McpWiz/releases/tag/v0.1.1) · [StartWiz catalog](https://batchrouter.github.io/StartWiz/)

## Windows

Download the ZIP for your Windows architecture and the release's `SHA256SUMS`. In PowerShell, run these commands from the download directory. Choose the ARM64 filename if you use Windows on ARM.

```powershell
$archive = 'mcpwiz-0.1.1-x86_64-pc-windows-msvc.zip'
$pattern = '^([0-9A-Fa-f]{64})[ \t]+\*?' + [regex]::Escape($archive) + '$'
$record = Select-String -LiteralPath 'SHA256SUMS' -Pattern $pattern
if (!$record -or @($record).Count -ne 1 -or (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $record.Matches[0].Groups[1].Value) {
    throw "SHA-256 verification failed for $archive"
}
Expand-Archive -LiteralPath $archive -DestinationPath "$env:LOCALAPPDATA\McpWiz" -ErrorAction Stop
& "$env:LOCALAPPDATA\McpWiz\mcpwiz.exe" --version
```

Use the full path in your MCP client configuration. To run `mcpwiz` by name from any PowerShell session, add `%LOCALAPPDATA%\McpWiz` to your user PATH and open a new session. For a package manager, see [McpWiz on StartWiz](https://batchrouter.github.io/StartWiz/#product-mcp).

## macOS and Linux

Use a POSIX-compatible shell, curl, tar and either `shasum` or `sha256sum`. The installer selects the native archive for your platform and compares it with the release checksum. The Linux archives target glibc 2.35 or later. The macOS packages target macOS 12 or later.

```sh
installer=$(curl -q -fsSL --proto '=https' --proto-redir '=https' https://github.com/BatchRouter/McpWiz/releases/download/v0.1.1/install.sh) && [ -n "$installer" ] && sh -c "$installer" sh v0.1.1
"${XDG_BIN_HOME:-$HOME/.local/bin}/mcpwiz" --version
```

The binary is installed under `${XDG_BIN_HOME:-$HOME/.local/bin}`. If you want to run `mcpwiz` from any terminal, add that directory to your PATH.

### Verify the installer

To check the script before running it, download `install.sh` and `SHA256SUMS` from the same tagged release into an empty directory. Extract the script's checksum line and check it before you run the script.

```sh
awk '$2 == "install.sh"' SHA256SUMS > installer.sha256
test -s installer.sha256 &&
  (if command -v sha256sum >/dev/null 2>&1; then
     sha256sum -c installer.sha256
   else
     shasum -a 256 -c installer.sha256
   fi) &&
  sh ./install.sh v0.1.1
```

### Portable archives

Choose the matching archive in the tagged release. Use the same checksum procedure with the archive's filename in the `awk` filter, then extract the verified archive with `tar -xzf`. Use the extracted binary's full path in your MCP client configuration.

| Platform | x64 | ARM64 |
| --- | --- | --- |
| Windows | `mcpwiz-0.1.1-x86_64-pc-windows-msvc.zip` | `mcpwiz-0.1.1-aarch64-pc-windows-msvc.zip` |
| macOS | `mcpwiz-0.1.1-x86_64-apple-darwin.tar.gz` | `mcpwiz-0.1.1-aarch64-apple-darwin.tar.gz` |
| Linux | `mcpwiz-0.1.1-x86_64-unknown-linux-gnu.tar.gz` | `mcpwiz-0.1.1-aarch64-unknown-linux-gnu.tar.gz` |

### MCP Bundle

`mcpwiz-0.1.1.mcpb` packages McpWiz for Claude Desktop and other clients that install MCP Bundles. It contains the Windows x64, macOS and Linux builds. The release's `SHA256SUMS` lists it too. [Install the bundle in Claude Desktop](clients.md#install-the-mcp-bundle)

## Install with Cargo

Use stable Rust and the native build tools described in [Build from source](../README.md#build-from-source).

```sh
cargo install --locked --git https://github.com/BatchRouter/McpWiz --tag v0.1.1 mcpwiz
mcpwiz --version
```

## Install the Wiz tools

McpWiz launches each backend as a separate process. Install the CLI build for the features you need. These are the backend releases used to define the v0.1.0 command interfaces.

| Tool | Executable names | Platform installers and commands |
| --- | --- | --- |
| SpaceWiz | `spacewiz-scan` or `swz` | [SpaceWiz v0.5.0 install guide](https://github.com/BatchRouter/SpaceWiz/blob/v0.5.0/README.md#install) |
| SearchWiz | `searchwiz-cli` or `srw` | [SearchWiz v0.3.1 install guide](https://github.com/BatchRouter/SearchWiz/blob/v0.3.1/README.md#install) |
| CopyWiz | `copywiz` or `cwz` | [CopyWiz v0.3.0 install guide](https://github.com/BatchRouter/CopyWiz/blob/v0.3.0/README.md#install) |
| ZipWiz | `zwz` | [ZipWiz v0.1.0 install guide](https://github.com/BatchRouter/ZipWiz/blob/v0.1.0/README.md#install) |

On Windows these binaries have the `.exe` extension. On Linux and macOS, if a shell installer puts the command in `~/.local/bin`, run `export PATH="$HOME/.local/bin:$PATH"` before launching a terminal client. Verify the backend by running its executable with `--help`.

GUI hosts may launch with a different PATH from your terminal. Launch McpWiz with an absolute executable override using `--spacewiz`, `--searchwiz`, `--copywiz` or `--zipwiz` if needed. If the CLI is bundled inside a macOS application, use the full path to its CLI binary. [Client examples](clients.md#backend-location)

The backend release platforms vary. SpaceWiz 0.5.0 and SearchWiz 0.3.1 publish x64 packages for Windows and Linux and support both Apple Silicon and Intel Macs. CopyWiz and ZipWiz also publish Windows and Linux ARM64 packages. On Linux ARM64, use the available backends or follow the SpaceWiz and SearchWiz source build instructions for their CLIs.

### Optional Windows suite install

On Windows x64, [Scoop](https://scoop.sh/) can install McpWiz and all four backends together. SpaceWiz, SearchWiz and ZipWiz also include their desktop apps. Run this in PowerShell to install from the published StartWiz manifests.

```powershell
$manifests = 'mcpwiz', 'spacewiz', 'searchwiz', 'copywiz', 'zipwiz' | ForEach-Object {
    "https://raw.githubusercontent.com/BatchRouter/StartWiz/main/bucket/$_.json"
}
scoop install @manifests
```

Run `mcpwiz --version` in a new PowerShell session and use `wiz_status` from your [configured client](clients.md) to check backend availability.

## Update or uninstall

When updating, verify the new release and restart your client after replacing its binary. Uninstall through the package manager you used, or remove the binary you installed manually. With Cargo run `cargo uninstall mcpwiz`. Remove the `mcpwiz` entry from the MCP client before restarting it. For Codex, run `codex mcp remove mcpwiz`.
