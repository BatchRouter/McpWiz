# Connect McpWiz to an MCP client

Install `mcpwiz` and the [Wiz backends you plan to use](install.md#install-the-wiz-tools) on the MCP host. Every client configuration starts a local process with the same arguments.

```text
mcpwiz --root <existing-directory> [--allow-write[=true|false]]
```

Choose an existing folder that contains the files you want to work with. Pass its absolute path for predictable startup when your client runs from elsewhere. Tool input paths are relative to that workspace. McpWiz uses standard input and standard output (stdio) as its transport. The client starts and manages the process. Tool results go back to your client, which determines how it processes those results.

## Codex

With the Codex CLI, the arguments after `--` describe the command that Codex should launch. These examples create a workspace in your home directory. Ensure your terminal can find the installed `mcpwiz` first. [Codex MCP configuration](https://learn.chatgpt.com/docs/extend/mcp?surface=cli#connect-codex-to-an-mcp-server)

**macOS and Linux**

```sh
mkdir -p "$HOME/mcpwiz-demo"
codex mcp add mcpwiz -- "$(command -v mcpwiz)" --root "$HOME/mcpwiz-demo"
codex mcp list
```

**Windows**

```powershell
$demo = New-Item -ItemType Directory -Force (Join-Path $env:USERPROFILE 'mcpwiz-demo')
codex mcp add mcpwiz -- (Get-Command mcpwiz).Source --root $demo.FullName
codex mcp list
```

You can also configure the same entry in `~/.codex/config.toml`. Use your actual executable and workspace paths. On Windows, TOML single quotes preserve the backslashes in a path.

```toml
[mcp_servers.mcpwiz]
command = 'C:\Users\sam\AppData\Local\McpWiz\mcpwiz.exe'
args = ['--root', 'C:\Users\sam\mcpwiz-demo']
```

Start a new Codex session and enter `/mcp` to check the connection. Ask “Use McpWiz to check which Wiz backends are available.” Once you see SearchWiz available, use the [first search example](../README.md#quick-start).

## Claude Desktop

### Install the MCP Bundle

Claude Desktop installs McpWiz from one file, without editing JSON. Download `mcpwiz-0.1.1.mcpb` from the [v0.1.1 release](https://github.com/BatchRouter/McpWiz/releases/tag/v0.1.1) and check it against the release's `SHA256SUMS` like the [portable archives](install.md#portable-archives).

1. Double-click `mcpwiz-0.1.1.mcpb`, or drag it onto **Settings** > **Extensions** in Claude Desktop.
2. Review the extension and choose **Install**.
3. Choose your **Workspace folder**. Tool paths are relative to it.
4. Leave **Allow new files** off for a read-only workspace. Turn it on only for a folder you trust Claude to add copies and archives to.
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
      "command": "C:\\Users\\sam\\AppData\\Local\\McpWiz\\mcpwiz.exe",
      "args": ["--root", "C:\\Users\\sam\\mcpwiz-demo"]
    }
  }
}
```

On macOS, the equivalent values might be `"/Users/sam/.local/bin/mcpwiz"` and `"/Users/sam/mcpwiz-demo"`. On Linux, they might be `"/home/sam/.local/bin/mcpwiz"` and `"/home/sam/mcpwiz-demo"`.

Quit Claude Desktop completely and reopen it. Check for McpWiz and its available tools in the **Connectors** menu in the composer. [Claude Desktop local MCP help](https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop)

## Backend location

McpWiz looks for the native backends once at startup. It checks the absolute entries in its PATH or uses the override you provide. A desktop app may inherit a different PATH from your terminal. Supply trusted executable paths when a backend is missing or when you want to select a specific installation.

```toml
[mcp_servers.mcpwiz]
command = '/home/sam/.local/bin/mcpwiz'
args = ['--root', '/home/sam/mcpwiz-demo', '--searchwiz', '/home/sam/.local/bin/srw', '--zipwiz', '/home/sam/.local/bin/zwz']
```

Use the same argument sequence in the Claude Desktop `args` array. The four override flags are `--spacewiz`, `--searchwiz`, `--copywiz` and `--zipwiz`.

Development builds also recognize `grepwiz`, `hashwiz` and `watchwiz` on PATH and accept `--grepwiz`, `--hashwiz` and `--watchwiz` executable overrides. Run `wiz_status` and check [the tool reference](tools.md#read-only-tools-in-development-builds) for the read-only commands your build supports.

## Enable writes

Append `--allow-write` to the launch arguments and restart the client. Launchers that always pass a value can use `--allow-write=true` or `--allow-write=false`. Choose a trusted workspace you intend the client to modify. The server exposes the copy, archive creation and archive extraction tools for that process. Use a new destination relative to the workspace for each write.

For both read-only and write-capable workspaces in one client, give each server entry a distinct name and supply its own `--root`. Use read-only for a folder you want to inspect. [Write workflow and limits](tools.md)

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Server disconnected at startup | Run the exact executable with `--version`. Then run it with the configured `--root`. A successful stdio launch waits silently for messages. Press Ctrl+C to stop the manual test. |
| Server missing from client | Verify the configuration file syntax, absolute executable path and existing root. Save it and fully restart the client. In Claude Desktop, check the Local MCP servers panel for logs. |
| Tool says its backend is unavailable | Ask the client to call `wiz_status`. Install the missing [Wiz tool](install.md#install-the-wiz-tools), or point the matching override flag at its CLI executable. Then restart the client. |
| Copy, create or extract is missing | Check for `--allow-write` in the launch arguments and restart the client. |
| Tool rejects a path | Use a path relative to the workspace, such as `reports/april.zip`. Confirm that inputs exist, the write destination is new and its parent exists. Use ordinary workspace paths for inputs and destinations. |
| Running manually produces no tool output | The executable is an MCP stdio server. Use the client to send requests and display results. If you launch it through a wrapper, send wrapper diagnostics to stderr. |
