# Install McpWiz

McpWiz runs on Windows, macOS and Linux on x64 and ARM64. Install it on the machine that runs your MCP client. Install the Wiz backend binaries you plan to use on the same machine. [v0.5.4 downloads and SHA-256 manifest](https://github.com/BatchRouter/McpWiz/releases/tag/v0.5.4) · [StartWiz catalog](https://batchrouter.github.io/StartWiz/)

## Universal installer

Download [McpWiz-Setup.ewz](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/McpWiz-Setup.ewz) and [SHA256SUMS](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/SHA256SUMS) from the same release. Compare the SHA-256 of the file with its entry in the checksum list. Open it with [ExeWiz](https://batchrouter.github.io/ExeWiz/), review its details and choose Install. The new menu entry opens desktop setup. Install the backend commands separately.

To inspect the package from a terminal without starting it, run `ewiz inspect McpWiz-Setup.ewz` and `ewiz test McpWiz-Setup.ewz`. Use `ewiz install McpWiz-Setup.ewz` to keep a managed copy. ExeWiz 0.5.1 supports these commands.

With a development version of ExeWiz that offers `ewiz exec`, you can run `ewiz exec McpWiz-Setup.ewz -- --version` in the foreground. For an unattended stdio connection, configure the client with an installed native `mwz` path and an explicit workspace. Avoid first-run approval prompts on the protocol stream.

## Windows

Run the [setup for x64](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-windows-x64-setup.exe) or the [setup for ARM64](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-windows-arm64-setup.exe). It installs for your account, adds McpWiz to the Start menu and puts `mwz` and `mcpwiz` on your PATH. It is not signed, so SmartScreen may show a prompt.

[install.ps1](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/install.ps1) installs only the commands and a Start menu entry, in `%LOCALAPPDATA%\McpWiz`. It checks the ZIP against `SHA256SUMS` first.

```powershell
& ([scriptblock]::Create((irm https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/install.ps1))) v0.5.4
```

To do that by hand, download the ZIP for your Windows architecture and the release's `SHA256SUMS`. In PowerShell, run these commands from the download directory. Choose the ARM64 filename if you use Windows on ARM.

```powershell
$archive = 'mcpwiz-0.5.4-x86_64-pc-windows-msvc.zip'
$pattern = '^([0-9A-Fa-f]{64})[ \t]+\*?' + [regex]::Escape($archive) + '$'
$record = Select-String -LiteralPath 'SHA256SUMS' -Pattern $pattern
if (!$record -or @($record).Count -ne 1 -or (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $record.Matches[0].Groups[1].Value) {
    throw "SHA-256 verification failed for $archive"
}
Expand-Archive -LiteralPath $archive -DestinationPath "$env:LOCALAPPDATA\McpWiz" -ErrorAction Stop
& "$env:LOCALAPPDATA\McpWiz\mwz.exe" --version
& "$env:LOCALAPPDATA\McpWiz\mwz.exe" desktop
```

Use the full path in your MCP client configuration. Add `%LOCALAPPDATA%\McpWiz` to your user PATH to run `mwz` or `mcpwiz` from new PowerShell sessions. Run `mwz desktop` to open desktop setup. [McpWiz on StartWiz](https://batchrouter.github.io/StartWiz/#product-mcp)

## macOS and Linux

Open the [disk image](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-macos-universal.dmg) on a Mac and drag McpWiz to Applications, or run the [package](https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/mcpwiz-macos-universal.pkg) to get `mwz` and `mcpwiz` on your PATH too. On Linux, install the DEB or RPM from the [downloads](../README.md#install) with your package manager.

To install only the commands for your account, use a POSIX-compatible shell, curl, tar and either `shasum` or `sha256sum`. The installer selects the native archive for your platform and compares it with the release checksum. The Linux archives target glibc 2.35 or later. The macOS packages target macOS 11 or later.

```sh
installer=$(curl -q -fsSL --proto '=https' --proto-redir '=https' https://github.com/BatchRouter/McpWiz/releases/download/v0.5.4/install.sh) && [ -n "$installer" ] && sh -c "$installer" sh v0.5.4
"${XDG_BIN_HOME:-$HOME/.local/bin}/mwz" --version
"${XDG_BIN_HOME:-$HOME/.local/bin}/mwz" desktop
```

The installer puts `mwz` and `mcpwiz` under `${XDG_BIN_HOME:-$HOME/.local/bin}`. Add that directory to your PATH to run either command by name. Desktop setup requires a graphical session with OpenGL and, on Linux, X11 or Wayland. On servers without a graphical session, configure the [stdio client connection](clients.md) directly.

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
  sh ./install.sh v0.5.4
```

### Portable archives

Choose the matching archive in the tagged release. Use the same checksum procedure with the archive's filename in the `awk` filter, then extract the verified archive with `tar -xzf`. Each archive contains both executable names. Use the full path to `mwz` in your MCP client configuration.

| Platform | x64 | ARM64 |
| --- | --- | --- |
| Windows | `mcpwiz-0.5.4-x86_64-pc-windows-msvc.zip` | `mcpwiz-0.5.4-aarch64-pc-windows-msvc.zip` |
| macOS | `mcpwiz-0.5.4-x86_64-apple-darwin.tar.gz` | `mcpwiz-0.5.4-aarch64-apple-darwin.tar.gz` |
| Linux | `mcpwiz-0.5.4-x86_64-unknown-linux-gnu.tar.gz` | `mcpwiz-0.5.4-aarch64-unknown-linux-gnu.tar.gz` |

### MCP Bundle

`mcpwiz-0.5.4.mcpb` packages McpWiz for Claude Desktop and other clients that install MCP Bundles. It contains the Windows x64, macOS and Linux builds. The release's `SHA256SUMS` lists it too. [Install the bundle in Claude Desktop](clients.md#install-the-mcp-bundle)

## Install with Cargo

Use stable Rust and the native build tools described in [Build from source](../README.md#build-from-source).

```sh
cargo install --locked --git https://github.com/BatchRouter/McpWiz --tag v0.5.4 mcpwiz
mwz --version
```

## Install the Wiz tools

Install the executables you plan to use with the [StoreWiz terminal picker](https://github.com/BatchRouter/StoreWiz#terminal-picker) or the individual [download cards](https://batchrouter.github.io/StartWiz/#downloads). McpWiz launches each backend as a separate process. `wiz_guide`, `benchwiz_read_report` and `copywiz_sync_preview` work without a backend executable.

| Backend | Executable | Release used in the stdio tests |
| --- | --- | --- |
| SpaceWiz | `spacewiz-scan` or `swz` | [v0.6.4](https://github.com/BatchRouter/SpaceWiz/releases/tag/v0.6.4) |
| SearchWiz | `searchwiz-cli` or `srw` | [v0.4.4](https://github.com/BatchRouter/SearchWiz/releases/tag/v0.4.4) |
| CopyWiz | `copywiz` or `cwz` | [v0.5.0](https://github.com/BatchRouter/CopyWiz/releases/tag/v0.5.0) |
| ZipWiz | `zwz` | [v0.3.7](https://github.com/BatchRouter/ZipWiz/releases/tag/v0.3.7) |
| GrepWiz | `gwz` or `grepwiz` | [v0.2.0](https://github.com/BatchRouter/GrepWiz/releases/tag/v0.2.0) |
| HashWiz | `hwz` or `hashwiz` | [v0.2.0](https://github.com/BatchRouter/HashWiz/releases/tag/v0.2.0) |
| WatchWiz | `wwz` or `watchwiz` | [v0.2.0](https://github.com/BatchRouter/WatchWiz/releases/tag/v0.2.0) |
| BenchWiz | `bwiz` or `benchwiz` | [v0.2.0](https://github.com/BatchRouter/BenchWiz/releases/tag/v0.2.0) |
| DiskWiz | `dwz` or `diskwiz` | [v0.2.0](https://github.com/BatchRouter/DiskWiz/releases/tag/v0.2.0) |
| ApiWiz | `awz` or `apiwiz` | [v0.2.0](https://github.com/BatchRouter/ApiWiz/releases/tag/v0.2.0) |
| ExeWiz | `ewiz` | [v0.5.0](https://github.com/BatchRouter/ExeWiz/releases/tag/v0.5.0) |
| TaskWiz | `twz` | [v0.1.0](https://github.com/BatchRouter/TaskWiz/releases/tag/v0.1.0) |
| StartWiz | `startwiz` | [v0.2.14](https://github.com/BatchRouter/StartWiz/releases/tag/v0.2.14) |

On Windows these binaries have the `.exe` extension. On Linux and macOS, if a shell installer puts the command in `~/.local/bin`, run `export PATH="$HOME/.local/bin:$PATH"` before launching a terminal client. Verify the backend by running its executable with `--help`.

GUI hosts may launch with a different PATH from your terminal. Use an absolute executable override such as `--grepwiz /home/sam/.local/bin/gwz`. For `startwiz_plan`, install or extract the standalone `startwiz` binary and use `--startwiz` if your client cannot find it. This legacy CLI plans from its bundled catalog. For current releases, check the StartWiz directory or use the [StoreWiz terminal picker](https://github.com/BatchRouter/StoreWiz#terminal-picker). On Windows, follow the PowerShell example there to run StoreWiz by its full path and wait for the prompts. If a CLI is bundled inside a macOS application, use the full path to its CLI binary. [Client examples](clients.md#backend-location)

Backend releases support different architectures. Check each release for your platform. On Windows, the optional desktop launch tools use the standalone Windows 11 x64 previews. Extract each portable archive and point McpWiz at its ordinary app executable. [FileWiz](https://batchrouter.github.io/DocWiz/filewiz/) · [KeyWiz](https://batchrouter.github.io/DocWiz/keywiz/) · [ShellWiz](https://batchrouter.github.io/DocWiz/shellwiz/) · [Desktop configuration](clients.md#enable-desktop-launchers-on-windows)

### Optional Windows suite install

On Windows x64, [Scoop](https://scoop.sh/) can install McpWiz and all four backends together. SpaceWiz, SearchWiz and ZipWiz also include their desktop apps. Run this in PowerShell to install from the published StartWiz manifests.

```powershell
$manifests = 'mcpwiz', 'spacewiz', 'searchwiz', 'copywiz', 'zipwiz' | ForEach-Object {
    "https://raw.githubusercontent.com/BatchRouter/StartWiz/main/bucket/$_.json"
}
scoop install @manifests
```

Run `mwz --version` in a new PowerShell session and use `wiz_status` from your [configured client](clients.md) to check backend availability.

## Update or uninstall

When updating, verify the new release and restart your client after replacing its binary. Uninstall through the package manager you used, or remove both executable names from the folder where you installed them. With Cargo run `cargo uninstall mcpwiz`. Remove the `mcpwiz` entry from the MCP client before restarting it. For Codex, run `codex mcp remove mcpwiz`.
