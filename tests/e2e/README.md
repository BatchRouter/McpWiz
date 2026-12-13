# Released backends over stdio

[McpWiz](../../README.md) / [Design and verification](../../docs/design.md) / Released backends over stdio

`stdio_release_smoke.py` starts the McpWiz executable supplied on the command line and uses the official MCP Python SDK to discover, list, and call its tools. It downloads pinned CLI packages from the four public Wiz releases, verifies SHA-256, and extracts them in a temporary directory. The test supports Windows x64, Linux x64, macOS Apple Silicon, and macOS Intel.

Run from the McpWiz repository with Python 3.12 or newer and network access to PyPI and GitHub Releases. The example uses the executable from [`cargo build --locked --release`](../../README.md#build-from-source). To test a public build, set `--mcpwiz` to the verified binary from a [release archive](../../docs/install.md).

```powershell
py -3.12 -m venv "$env:TEMP/mcpwiz-e2e-client"
& "$env:TEMP/mcpwiz-e2e-client/Scripts/python.exe" -m pip install -r tests/e2e/requirements.txt
& "$env:TEMP/mcpwiz-e2e-client/Scripts/python.exe" tests/e2e/stdio_release_smoke.py --mcpwiz target/release/mcpwiz.exe
```

```sh
python3 -m venv /tmp/mcpwiz-e2e-client
/tmp/mcpwiz-e2e-client/bin/python -m pip install -r tests/e2e/requirements.txt
/tmp/mcpwiz-e2e-client/bin/python tests/e2e/stdio_release_smoke.py --mcpwiz target/release/mcpwiz
```

The [test source](stdio_release_smoke.py) records the exact package names, versions and hashes. The client negotiates MCP protocol versions `2026-07-28` and `2025-11-25` in separate sessions and prints a `PASS` line for each completed check.

The fixtures contain generated files, a synthetic default SearchWiz index and a private executable search path. Assertions cover the read-only and write-enabled tool lists, byte-for-byte copies and restores, archive listing and integrity, exact scan totals, scoped filename results, unavailable backends, and refusals outside the workspace or at existing destinations. A directory junction on Windows or a symbolic link on macOS and Linux checks that scan and search skip a target outside the workspace.
