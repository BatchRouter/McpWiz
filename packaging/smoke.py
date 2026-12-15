"""Exercise the executable and Unix installer from a built portable archive."""

import argparse
import json
import os
from pathlib import Path
from queue import Empty, Queue
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory, TemporaryFile
from threading import Thread

from release import ROOT, TARGETS, asset_name, binary_name, checked_contents, manifest_version, sha256sum


def run_version(binary, version):
    result = subprocess.run([binary, "--version"], check=True, capture_output=True, text=True, timeout=15)
    if result.stdout.strip() != f"{binary.stem} {version}" or result.stderr:
        raise ValueError(f"Unexpected version response: {result.stdout!r} {result.stderr!r}")


def stdout_lines(stream, lines):
    for line in stream:
        lines.put(line)
    lines.put(None)


def read_response(lines):
    line = lines.get(timeout=15)
    if line is None:
        raise ValueError("McpWiz closed stdout before responding")
    return json.loads(line)


def send_message(process, message):
    process.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
    process.stdin.flush()


def check_help(binary):
    help_result = subprocess.run([binary, "--help"], check=True, capture_output=True, text=True, timeout=15)
    if any(term not in help_result.stdout for term in ("--root", "stdio", "desktop")):
        raise ValueError("Help output must describe --root, stdio and desktop setup")
    desktop = subprocess.run([binary, "desktop", "--help"], check=True, capture_output=True, text=True, timeout=15)
    if "workspace directory" not in desktop.stdout:
        raise ValueError("Desktop help must document workspace preselection")


def check_stdio(command):
    """Initialize an MCP session with the launch command and return the listed tool names."""
    client = {"name": "McpWiz package check", "version": "1"}
    protocol = "2024-11-05"
    with TemporaryFile(mode="w+t", encoding="utf-8") as errors, subprocess.Popen(
        command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=errors,
        text=True, encoding="utf-8",
    ) as process:
        lines = Queue()
        reader = Thread(target=stdout_lines, args=(process.stdout, lines), daemon=True)
        reader.start()
        try:
            send_message(process, {"id": 1, "method": "initialize",
                         "params": {"protocolVersion": protocol, "capabilities": {}, "clientInfo": client}})
            initialize = read_response(lines)
            if initialize.get("id") != 1 or initialize.get("result", {}).get("protocolVersion") != protocol:
                raise ValueError(f"Unexpected initialize response: {initialize}")
            send_message(process, {"method": "notifications/initialized"})
            send_message(process, {"id": 2, "method": "tools/list"})
            tools = read_response(lines)
            listed = tools.get("result", {}).get("tools")
            if tools.get("id") != 2 or not isinstance(listed, list) or not listed:
                raise ValueError(f"Unexpected tools/list response: {tools}")
            process.stdin.close()
            if process.wait(timeout=15) != 0 or lines.get(timeout=15) is not None:
                raise ValueError("McpWiz did not shut down cleanly or wrote extra stdout")
            return [tool.get("name") for tool in listed]
        except Empty as error:
            raise TimeoutError("McpWiz did not respond over stdio in time") from error
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=15)
            reader.join(timeout=15)
            errors.seek(0)
            sys.stderr.write(errors.read())


def check_unix_installer(archive, version, workspace):
    fixtures = workspace / "fixtures"
    fixtures.mkdir()
    shutil.copyfile(archive, fixtures / archive.name)
    sums = fixtures / "SHA256SUMS"
    sums.write_text(f"{sha256sum(archive)}  {archive.name}\n", encoding="ascii")
    tools = workspace / "tools"
    tools.mkdir()
    curl = tools / "curl"
    curl.write_text("""#!/bin/sh
set -eu
while [ "$#" -gt 2 ]; do shift; done
case "$2" in
    "https://github.com/BatchRouter/McpWiz/releases/download/$MCPWIZ_TEST_TAG/"*)
        cp "$MCPWIZ_TEST_FIXTURES/${2##*/}" "$1" ;;
    *) exit 2 ;;
esac
""", encoding="ascii")
    curl.chmod(0o755)
    destination = workspace / "custom bin"
    env = dict(os.environ, HOME=str(workspace), PATH=str(tools) + os.pathsep + os.environ["PATH"],
               MCPWIZ_TEST_FIXTURES=str(fixtures), MCPWIZ_TEST_TAG=f"v{version}")
    installer = ["sh", ROOT / "install.sh", f"v{version}"]

    env.pop("XDG_BIN_HOME", None)
    subprocess.run(installer, env=env, check=True, timeout=30)
    for name in ("mwz", "mcpwiz"):
        run_version(workspace / ".local/bin" / name, version)

    env["XDG_BIN_HOME"] = str(destination)
    subprocess.run(installer, env=env, check=True, timeout=30)
    subprocess.run(installer, env=env, check=True, timeout=30)
    installed = {path: path.read_bytes() for path in (destination / "mwz", destination / "mcpwiz")}
    for path in installed:
        run_version(path, version)
        check_stdio([path, "--root", workspace])

    sums.write_text(f"{'0' * 64}  {archive.name}\n", encoding="ascii")
    result = subprocess.run(installer, env=env, capture_output=True, text=True, timeout=30)
    if result.returncode == 0 or "Checksum mismatch" not in result.stderr:
        raise ValueError("Installer accepted an archive with a mismatched checksum")
    if set(destination.iterdir()) != installed.keys() or any(
        path.read_bytes() != body for path, body in installed.items()
    ):
        raise ValueError("Installer modified the installed commands when checksum verification failed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True, choices=TARGETS)
    parser.add_argument("--archive", required=True, type=Path)
    parser.add_argument("--real-backends", action="store_true", help="Run the official MCP client's integration test")
    args = parser.parse_args()
    version = manifest_version()
    if args.archive.name != asset_name(version, args.target):
        parser.error("The archive filename must match the Cargo version and target")
    contents = checked_contents(args.archive, args.target)
    with TemporaryDirectory(prefix="mcpwiz-package-") as temp_dir:
        workspace = Path(temp_dir).resolve()
        for name, body in contents.items():
            (workspace / name).write_bytes(body)
        root = workspace / "approved root"
        root.mkdir()
        for name in ("mcpwiz", "mwz"):
            binary = workspace / binary_name(args.target, name)
            binary.chmod(0o755)
            run_version(binary, version)
            check_help(binary)
            check_stdio([binary, "--root", root])
        if os.name != "nt":
            check_unix_installer(args.archive, version, workspace)
        if args.real_backends:
            harness = ROOT / "tests/e2e/stdio_release_smoke.py"
            subprocess.run([sys.executable, harness, "--mcpwiz", binary], cwd=ROOT, check=True, timeout=600)


if __name__ == "__main__":
    main()
