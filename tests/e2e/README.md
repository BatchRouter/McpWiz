# Released backends over stdio

`stdio_release_smoke.py` starts the McpWiz executable supplied on the command line and uses the official MCP Python SDK to discover, list, and call its tools. It downloads pinned CLI packages from the four public Wiz releases, verifies SHA-256, and extracts them in a temporary directory. The test supports Windows x64, Linux x64, macOS Apple Silicon, and macOS Intel.

Run from the McpWiz repository with Python 3.12 or newer and network access to PyPI and GitHub Releases. Point `--mcpwiz` to a built binary or the executable from an unpacked release package.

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

The test uses generated files, a synthetic default SearchWiz index, and a private executable search path. It checks both MCP protocol eras, read-only and write-enabled tool surfaces, copies and restores, archive listing and integrity, exact scan totals, scoped filename results, unavailable backends, and rejected workspace escapes and overwrites. It creates a directory junction on Windows or a symbolic link on macOS and Linux to test that scan and search leave the target outside the workspace alone.
