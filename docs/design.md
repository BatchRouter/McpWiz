# How McpWiz works

McpWiz is a local stdio server. An MCP client starts it as a child process with a workspace root. The server advertises typed tools and dispatches operation requests to a named native Wiz backend. It responds on standard output with MCP messages. Diagnostics from the server go to standard error.

## Use the existing tools

SpaceWiz already scans apparent filesystem usage. SearchWiz indexes names, CopyWiz handles verified copies and ZipWiz implements archive formats. McpWiz translates tool arguments into the documented CLI commands and converts their outputs into small result objects. The [pinned backend releases](install.md#install-the-wiz-tools) define which CLI interfaces McpWiz uses. StartWiz helps users install the tools and CoreWiz publishes shared suite components and research.

The [MCP Rust SDK](https://github.com/modelcontextprotocol/rust-sdk) handles transport and protocol negotiation. The release integration test checks the stdio session with protocol versions `2026-07-28` and `2025-11-25`. See [the tool reference](tools.md) for available operations and arguments.

## Workspace and execution model

- Each process uses one existing workspace directory. Tool input paths use that root as their base. Direct path validation rejects links, Windows reparse points, special files and paths on other Unix devices. Copy and archive creation check recursive input trees before forwarding them. Scan and search rely on the native traversal rules, with skipped entries reported or omitted from results.
- McpWiz resolves native executable paths when starting. It uses absolute PATH entries or trusted explicit executable overrides. It passes arguments directly to the chosen executable and uses a private working directory and an isolated process environment. Search uses its own temporary index for each call. McpWiz disables external ZipWiz archive helpers.
- With writes enabled, copy, create and extract first write into a staging directory beside the destination. McpWiz publishes the result at a new path only after the backend reports success. The publish operation refuses to replace an existing path.
- The optional GrepWiz tool validates its input tree before searching. HashWiz takes explicit file paths and WatchWiz monitors one existing directory with a time and event limit. The BenchWiz tool reads an existing bounded JSON file. When the CopyWiz CLI advertises dry-run sync, McpWiz can compare two validated directory trees using that mode.

Choose a trusted root and trusted executables. These path guards assume the workspace remains stable while a call runs. McpWiz and its backends run with the account permissions of their host, with no operating-system sandbox.

## Operation limits

| Limit | Default and behavior |
| --- | --- |
| Backend runtime and recursive checks | 60 seconds per backend invocation or recursive tree check. Set `--timeout-seconds` to 1–3600 at launch. A client may impose its own timeout. |
| Recursive check entries | 500,000 entries per check. Set `--max-tree-entries` to 1–20,000,000 at launch. |
| Output | 2 MiB per backend stdout or stderr stream. |
| Input | Up to 64 KiB per incoming JSON-RPC line. |
| Concurrent operations | One active backend operation per server process. `wiz_status` remains available while that operation runs. |

## Verification

The test fixtures use ordinary files with known sizes, matching filenames, archive inputs and paths that exercise workspace enforcement. [The integration test guide](../tests/e2e/README.md) shows how to reproduce the checks over stdio with the MCP Python SDK and verified public backend packages. The suite compares actual file counts and byte totals, search paths and restored file contents. It also checks read-only discovery, missing backends and refusal to overwrite or follow paths outside the workspace.

Those are functional checks. Timing and compression measurements for the underlying tools are published in the [CoreWiz research index](https://batchrouter.github.io/CoreWiz/#research).
