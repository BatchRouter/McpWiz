# Connect McpWiz to an MCP client

Install McpWiz and the [Wiz backends you plan to use](install.md#install-the-wiz-tools) on the MCP host. Every client configuration starts a local process with the same arguments.

```text
mwz --root <existing-directory> [--allow-write[=true|false]]
```

Choose an existing folder that contains the files you want to work with. Pass its absolute path for predictable startup when your client runs from elsewhere. Tool input paths are relative to that workspace. McpWiz uses standard input and standard output (stdio) as its transport. The client starts and manages the process. Tool results go back to your client, which determines how it processes those results.

The `mcpwiz` executable name still works with the same arguments.

## Desktop setup

Run `mwz desktop` or open the McpWiz Start menu shortcut on Windows after installing through StartWiz. Use **Browse** to choose a workspace. The **Backends** tab shows executable paths found on this app's PATH with links for missing tools. Use **Refresh** after an install and reopen McpWiz if the installer changed your PATH. From **Setup**, select the permissions you need, choose **Codex** or **Claude Desktop**, and generate the configuration. **Use absolute backend paths** includes the detected paths in the configuration so your client can use the same commands.

Copy the result into the appropriate client configuration and restart the client. Merge it with your existing entries. If your client's PATH differs and a backend was missing during setup, supply its executable path using the matching [override](#backend-location).

McpWiz 0.5.2 shows a border around each settings group by default. To hide it, open **Themes** in [ShellWiz](https://batchrouter.github.io/ShellWiz/) and turn off **Show settings borders**. The choice applies to other Wiz apps that use DesignWiz 0.9 or later. Your client configuration and tool permissions stay the same.

## Codex

With the Codex CLI, the arguments after `--` describe the command that Codex should launch. These examples create a workspace in your home directory. Ensure your terminal can find `mwz` first. [Codex MCP configuration](https://learn.chatgpt.com/docs/extend/mcp?surface=cli#connect-codex-to-an-mcp-server)

**macOS and Linux**

```sh
mkdir -p "$HOME/mcpwiz-demo"
codex mcp add mcpwiz -- "$(command -v mwz)" --root "$HOME/mcpwiz-demo"
codex mcp list
```

**Windows**

```powershell
$demo = New-Item -ItemType Directory -Force (Join-Path $env:USERPROFILE 'mcpwiz-demo')
codex mcp add mcpwiz -- (Get-Command mwz).Source --root $demo.FullName
codex mcp list
```

You can also configure the same entry in `~/.codex/config.toml`. Use your actual executable and workspace paths. On Windows, TOML single quotes preserve the backslashes in a path.

```toml
[mcp_servers.mcpwiz]
command = 'C:\Users\sam\AppData\Local\McpWiz\mwz.exe'
args = ['--root', 'C:\Users\sam\mcpwiz-demo']
```

Start a new Codex session and enter `/mcp` to check the connection. Ask “Use McpWiz to check which Wiz backends are available.” Once you see SearchWiz available, use the [first search example](../README.md#quick-start).

## Claude Desktop

### Install the MCP Bundle

Claude Desktop installs McpWiz from one file, without editing JSON. Download `mcpwiz-0.5.2.mcpb` from the [v0.5.2 release](https://github.com/BatchRouter/McpWiz/releases/tag/v0.5.2) and check it against the release's `SHA256SUMS` like the [portable archives](install.md#portable-archives).

1. Double-click `mcpwiz-0.5.2.mcpb`, or drag it onto **Settings** > **Extensions** in Claude Desktop.
2. Review the extension and choose **Install**.
3. Choose your **Workspace folder**. Tool paths are relative to it.
4. Leave **Allow new files** off for a read-only workspace. Enable it when you want Claude to add copies or archives, or run the temporary-file I/O tool.
5. Enable the extension. Check for McpWiz and its tools in the **Connectors** menu in the composer, then ask “Use McpWiz to check which Wiz backends are available.”

The bundle includes McpWiz for Windows x64, macOS on Apple Silicon and Intel, and Linux x64 and ARM64. Windows on ARM runs the x64 build under emulation. For the native ARM64 build, use the [manual configuration](#manual-configuration) with the ARM64 ZIP. Install the [Wiz backends](install.md#install-the-wiz-tools) separately. On macOS and Linux the bundle also looks in `${XDG_BIN_HOME:-$HOME/.local/bin}`, where the Wiz installers put them. On Windows, Scoop adds them to your user PATH. To change the folder or write mode later, open McpWiz under **Settings** > **Extensions**.

McpWiz is also listed in the [MCP Registry](https://registry.modelcontextprotocol.io/v0.1/servers?search=io.github.BatchRouter/mcpwiz) as `io.github.BatchRouter/mcpwiz`, so clients that browse the registry can find the same bundle.

### Manual configuration

Open Claude Desktop settings, select **Developer** and choose **Edit Config**. Add the `mcpwiz` entry under `mcpServers` in `claude_desktop_config.json`. Preserve existing entries. [MCP guide for Claude Desktop](https://modelcontextprotocol.io/docs/develop/connect-local-servers)

| Platform | Configuration file |
| --- | --- |
| Windows | `%APPDATA%\Claude\claude_desktop_config.json` |
| macOS | `~/Library/Application Support/Claude/claude_desktop_config.json` |
| Linux | `~/.config/Claude/claude_desktop_config.json` |

This example uses the portable Windows install location. Replace both paths with your own paths and keep the JSON backslash escapes.

```json
{
  "mcpServers": {
    "mcpwiz": {
      "command": "C:\\Users\\sam\\AppData\\Local\\McpWiz\\mwz.exe",
      "args": ["--root", "C:\\Users\\sam\\mcpwiz-demo"]
    }
  }
}
```

On macOS, the equivalent values might be `"/Users/sam/.local/bin/mwz"` and `"/Users/sam/mcpwiz-demo"`. On Linux, they might be `"/home/sam/.local/bin/mwz"` and `"/home/sam/mcpwiz-demo"`.

Quit Claude Desktop completely and reopen it. Check for McpWiz and its available tools in the **Connectors** menu in the composer. [Claude Desktop local MCP help](https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop)

## Backend location

McpWiz looks for the native backends once at startup. It checks the absolute entries in its PATH or uses the override you provide. A desktop app may inherit a different PATH from your terminal. Supply trusted executable paths when a backend is missing or when you want to select a specific installation.

```toml
[mcp_servers.mcpwiz]
command = '/home/sam/.local/bin/mwz'
args = ['--root', '/home/sam/mcpwiz-demo', '--searchwiz', '/home/sam/.local/bin/srw', '--zipwiz', '/home/sam/.local/bin/zwz']
```

Use the same argument sequence in the Claude Desktop `args` array. The overrides are `--exewiz`, `--taskwiz`, `--spacewiz`, `--searchwiz`, `--copywiz`, `--zipwiz`, `--grepwiz`, `--hashwiz`, `--watchwiz`, `--benchwiz`, `--diskwiz`, `--apiwiz` and `--startwiz`. Windows desktop overrides are `--filewiz`, `--keywiz` and `--shellwiz`.

## Package checks and process activity

Use `--exewiz` with the absolute path to `ewiz` to verify packages without opening them. The file must be inside the workspace. Process names can reveal activity across the whole computer. Select **Share process activity** or add `--allow-process-list` to enable `taskwiz_list` on a trusted connection. Set `--taskwiz` to the absolute path to `twz` if needed. No process control is exposed.

## Enable writes

Append `--allow-write` to the launch arguments and restart the client. Launchers that always pass a value can use `--allow-write=true` or `--allow-write=false`. The process can then copy files, create or extract archives and run BenchWiz on a short-lived file in the server's temporary directory. Use a new workspace-relative destination for copies and archive operations.

For both read-only and write-capable workspaces in one client, give each server entry a distinct name and supply its own `--root`. Use read-only for a folder you want to inspect. [Write workflow and limits](tools.md)

## Enable HTTP GET for specific URLs

Append an `--api-url` argument for each complete URL you approve and restart the client. Use trusted read-only endpoints without secrets in the URL or response. The URL in an MCP call must match the configured string exactly, including its query if present. Requests use GET with a bounded text response and do not follow redirects. This setting is independent of `--allow-write`.

```toml
[mcp_servers.mcpwiz]
command = '/home/sam/.local/bin/mwz'
args = ['--root', '/home/sam/mcpwiz-demo', '--api-url', 'http://127.0.0.1:8080/health']
```

In this example, a local service must already provide the health endpoint at that address. See [the HTTP tool reference](tools.md#http-tool).

## Enable desktop launchers on Windows

Install the portable Windows previews and add `--allow-desktop` to the launch arguments. If the commands are outside the client's PATH, point `--filewiz`, `--keywiz` and `--shellwiz` at their ordinary app executables. FileWiz can open a directory inside the workspace. KeyWiz and ShellWiz open ordinary user windows. Once open, the apps run under your Windows account and you interact with them directly. The workspace path rules apply to MCP calls.

```toml
[mcp_servers.mcpwiz]
command = 'C:\Users\sam\AppData\Local\McpWiz\mwz.exe'
args = ['--root', 'C:\Users\sam\mcpwiz-demo', '--allow-desktop', '--filewiz', 'C:\Users\sam\Apps\FileWiz\FileWiz.exe']
```

Use the manual client setup when you need extra launch arguments. The one-file bundle prompts for the workspace and write setting.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Server disconnected at startup | Run the exact executable with `--version`. Then run it with the configured `--root`. A successful stdio launch waits silently for messages. Press Ctrl+C to stop the manual test. |
| Server missing from client | Verify the configuration file syntax, absolute executable path and existing root. Save it and fully restart the client. In Claude Desktop, check the Local MCP servers panel for logs. |
| Tool says its backend is unavailable | Ask the client to call `wiz_status`. Install the missing [Wiz tool](install.md#install-the-wiz-tools), or point the matching override flag at its CLI executable. Then restart the client. |
| Copy, create, extract or I/O benchmark is missing | Check for `--allow-write` in the launch arguments and restart the client. |
| HTTP or Windows desktop tools are missing | Add the applicable `--api-url` or `--allow-desktop` option in the manual client setup and restart. |
| Tool rejects a path | Use a path relative to the workspace, such as `reports/april.zip`. Confirm that inputs exist, the write destination is new and its parent exists. Use ordinary workspace paths for inputs and destinations. |
| Running manually produces no tool output | The executable is an MCP stdio server. Use the client to send requests and display results. If you launch it through a wrapper, send wrapper diagnostics to stderr. |
