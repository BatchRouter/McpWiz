# McpWiz development

McpWiz connects local MCP clients to the public Wiz command-line tools. Follow the [CoreWiz development guide](https://github.com/BatchRouter/CoreWiz/blob/main/AI/instructions/development.md), [site and README design guide](https://github.com/BatchRouter/CoreWiz/blob/main/AI/instructions/design.md), and [release guide](https://github.com/BatchRouter/CoreWiz/blob/main/AI/instructions/releases.md).

Develop from `dev`, review the change through a pull request, and promote the tested revision to `main` before tagging. For coordinated product work, use the [suite release checklist](https://github.com/BatchRouter/CoreWiz/blob/dev/.fleet/mcpwiz-release.md).

Keep tool schemas, executable arguments, and client configuration examples in agreement. Reserve stdout for MCP traffic when serving. Exercise changes with a real MCP client and the public backend versions they support. Use a disposable workspace and generated files for verification. Check read-only and write-enabled behavior, missing backends and paths outside the workspace.

Publish only approved public Wiz material and licensed dependencies. Use the BatchRouter name and homepage for publisher attribution.

Before you change a window, start [live mode](https://github.com/BatchRouter/CoreWiz/blob/dev/AI/instructions/live.md), so that the person can see each change on the screen.
