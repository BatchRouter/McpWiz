<p align="center"><img src="../../.github/wiz-mark.svg" width="64" height="64" alt="McpWiz"></p>

# Released backends over stdio

[McpWiz](../../README.md) / [Design and verification](../../docs/design.md) / Released backends over stdio

`stdio_release_smoke.py` starts the supplied McpWiz executable and uses the official MCP Python SDK to discover, list, and call its tools. It downloads thirteen pinned public Wiz CLI releases, verifies SHA-256 and the reported version, then runs the backends from a temporary directory. The test supports Windows x64, Linux x64, macOS Apple Silicon, and macOS Intel.

Run from the McpWiz repository with Python 3.12 or newer and network access to PyPI and GitHub Releases. The example uses the executable from [`cargo build --locked --release`](../../README.md#build-from-source). To test a public build, set `--mcpwiz` to the verified binary from a [release archive](../../docs/install.md).

```powershell
py -3.12 -m venv "$env:TEMP/mcpwiz-e2e-client"
& "$env:TEMP/mcpwiz-e2e-client/Scripts/python.exe" -m pip install -r tests/e2e/requirements.txt
& "$env:TEMP/mcpwiz-e2e-client/Scripts/python.exe" tests/e2e/stdio_release_smoke.py --mcpwiz target/release/mwz.exe
```

```sh
python3 -m venv /tmp/mcpwiz-e2e-client
/tmp/mcpwiz-e2e-client/bin/python -m pip install -r tests/e2e/requirements.txt
/tmp/mcpwiz-e2e-client/bin/python tests/e2e/stdio_release_smoke.py --mcpwiz target/release/mwz
```

On Intel Macs, install Xcode Command Line Tools, Rust and OpenSSL 3 before running the test. The MCP SDK requires `cryptography` through PyJWT. PyPI ships macOS wheels for Apple Silicon, so pip builds the pinned source archive on Intel. If you use Homebrew, set `export OPENSSL_DIR="$(brew --prefix openssl@3)"` before installing the client.

`requirements.txt` pins the client dependencies by hash. When updating `cryptography`, update the Intel Mac source URL in `requirements.in` to the same release as the wheels. Regenerate the lock from this directory with the command in its header.

The [release pins](release_pins.json) list the exact package names, versions and hashes. The client negotiates MCP protocol versions `2026-07-28` and `2025-11-25` in separate sessions and prints a `PASS` line for each completed check.

The fixtures contain generated files, a synthetic default SearchWiz index and a private executable search path. The default session checks scoped filename and content search, hashes, filesystem watch events, a sync preview, a virtual GPT plan, BenchWiz report reading, DocWiz guide links and StartWiz dry runs. The write-enabled session verifies byte-for-byte copies and restores, built-in ZWZ, ZIP, 7z and TAR.GZ archives, and a 1 MiB temporary-file benchmark.

A directory junction on Windows or a symbolic link on macOS and Linux tests the workspace boundary. Missing CLIs, overlapping copy paths, existing destinations and out-of-scope paths return errors. Desktop launch tools and HTTP requests need separate opt-ins. The HTTP test uses a loopback fixture to verify URL matching, sanitized responses and disabled redirects. It never contacts an external API.


## ExeWiz and TaskWiz

The release smoke test runs this check automatically. To run it on its own, use the verified ExeWiz 0.5.1 kit with its Orbit.ewz fixture and TaskWiz 0.1.0. With the same Python environment, supply absolute paths to the built server and the extracted files.

```sh
python tests/e2e/package_and_process.py /path/to/mwz /path/to/ewiz /path/to/twz /path/to/Orbit.ewz
```

The test compares inspection and extraction results, checks the workspace for changed files, and rejects corrupt packages, links outside the workspace and unexpected launch flags. It also compares the operations advertised for each project with the client tool list before and after enabling simulated process snapshots.

## Codex discovery

After [registering McpWiz](../../docs/clients.md#codex) with the default read-only permissions, run `python tests/e2e/codex_discovery.py` from the repository root in the Python environment above. The check uses the installed Codex CLI and its current configuration. It starts a fresh local app server, requests the catalog for `mcpwiz` and verifies the names and input schemas. It fails if any opt-in tool is visible. It does not change settings, start a chat, request a model response or call a Wiz backend.

This check uses the experimental app-server protocol tested with Codex CLI 0.172.0. Use the stdio tests above to verify real backend calls independently of Codex.
