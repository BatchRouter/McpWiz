# How McpWiz works

McpWiz is a local stdio server. An MCP client starts `mwz` or `mcpwiz` as a child process with a workspace root. The server advertises typed tools and dispatches operation requests to a named native Wiz backend. It responds on standard output with MCP messages. Diagnostics from the server go to standard error.

## Use the existing tools

McpWiz translates typed requests into fixed CLI calls and converts their outputs into small result objects. Use the [pinned backend releases](install.md#install-the-wiz-tools) when reproducing the tool checks. The built-in guide links 20 Wiz projects to their documentation, including the ExeWiz package launcher. StartWiz supplies dry-run installation plans through its separate executable.

McpWiz derives project operations from the permission-filtered tool list at startup. Both discovery calls use that snapshot. Package inspection and extraction share a workspace path check. The extraction tool calls `ewiz test <path> --json` and requires a complete result for every declared target with execution disabled. Both tools omit the update channel from the response.

`mwz desktop` uses the same workspace validation, permissions, executable lookup and tool list to check a local client configuration. The app copies settings for the client to use on its next start. Checking the settings leaves the workspace and client configuration files untouched.

The [MCP Rust SDK](https://github.com/modelcontextprotocol/rust-sdk) handles transport and protocol negotiation. The release integration test checks the stdio session with protocol versions `2026-07-28` and `2025-11-25`. See [the tool reference](tools.md) for available operations and arguments.

## Workspace and execution model

- Each process uses one existing workspace directory. Tool input paths use that root as their base. Direct path validation rejects links, Windows reparse points, special files and paths on other Unix devices. Copy and archive creation check recursive input trees before forwarding them. Scan, search and watch rely on the native traversal rules, with skipped entries reported or omitted from results.
- McpWiz resolves native executable paths when starting. It uses absolute PATH entries or trusted explicit executable overrides. It passes arguments directly to the chosen executable and uses a private working directory and an isolated process environment. Search uses its own temporary index for each call. McpWiz disables external ZipWiz archive helpers.
- With writes enabled, copy, create and extract first write into a staging directory beside the destination. McpWiz publishes the result at a new path only after the backend reports success. The publish operation refuses to replace an existing path.
- BenchWiz can read an existing report. With writes enabled it can also measure I/O in a private temporary directory. DiskWiz receives an edit plan for a hypothetical blank image and reports the projected geometry.
- HTTP GET is a separate opt-in. The operator supplies complete, exact URLs. The fixed GET reads a limited text preview and does not follow redirects. An approved service can still record requests and return sensitive text, so choose trusted endpoints whose responses you intend the client to read.
- On Windows, desktop launchers are a separate opt-in. FileWiz's starting directory is checked against the workspace. The three desktop apps run as ordinary interactive processes under your account, outside McpWiz's workspace controls. Use the original app executables for the preview launchers.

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

The test fixtures use ordinary files with known sizes and paths that exercise workspace enforcement. The stdio test connects through the MCP Python SDK and uses checksum-verified public backend packages. It checks actual outputs, tool availability and configuration gates, including a local HTTP fixture for URL matching and bounded responses. The interactive desktop preview windows are separate from the CLI fixture matrix. [Reproduce the checks](../tests/e2e/README.md)

Those are functional checks. Timing and compression measurements for the underlying tools are published in the [CoreWiz research index](https://batchrouter.github.io/CoreWiz/#research).

## Check the Linux desktop dependencies

McpWiz 0.5.3 updates the Linux accessibility path through AccessKit and AT-SPI. The previous lockfile used zbus 5.19.0 and zvariant 5.15.1. The [release notes](releases/0.5.3.md) link the three RustSec reports affecting those versions.

Run these checks when changing the desktop dependencies.

```sh
cargo tree --locked --target x86_64-unknown-linux-gnu -e normal,build -i zbus
cargo tree --locked --target aarch64-unknown-linux-gnu -e normal,build -i zvariant
cargo audit --file Cargo.lock
```

The 0.5.3 build resolves zbus 5.19.2 and zvariant 5.15.2. Check both Linux target graphs and the third-party notices in the Linux archives. The standalone zvariant, zvariant_derive and zbus_names crates have separate maintenance warnings. Review those again when upgrading the shared desktop stack. The pinned Python client under tests/e2e is a test dependency. The server and MCP bundle run without it.

## Verify the MCP Registry publication

The tag workflow uses the release files already checked on the pull request when the source tree matches. Native checks accept that reuse only when the earlier workflow passed. The [registry job](../.github/workflows/build.yml) explicitly checks for a successful build and native checks on the official version tag. This allows publication when the bundle installation matrix was skipped for a tested tree. A failed gate or a cancelled run blocks publication. [GitHub Actions status functions](https://docs.github.com/en/actions/reference/workflows-and-actions/expressions#status-check-functions)

Run `python -B packaging/test_registry.py` to check the workflow and digest handling with fixtures. After publication check the release job, the public [MCP Registry listing](https://registry.modelcontextprotocol.io/?q=mcpwiz) and the bundle hash. The registry package URL and SHA-256 must match the released MCP bundle. If publishing failed, re-run the failed jobs on that same tag. The preparation step accepts an identical registry entry and stops on a conflicting digest.
