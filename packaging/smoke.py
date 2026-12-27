"""Talks to the server in a built archive. BuildWiz runs it on every system: smoke.py <archive>"""

import hashlib
import json
import os
from pathlib import Path
import platform
from queue import Empty, Queue
import shutil
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory, TemporaryFile
from threading import Thread
import tomllib
import venv


ROOT = Path(__file__).resolve().parents[1]


def manifest_version():
    return tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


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


def check_default_folder(archive, version, workspace):
    """install.sh without XDG_BIN_HOME. BuildWiz checks it with that folder, an update and a damaged file."""
    downloads, tools = workspace / "downloads", workspace / "tools"
    downloads.mkdir()
    tools.mkdir()
    shutil.copyfile(archive, downloads / archive.name)
    (downloads / "SHA256SUMS").write_text(f"{sha256(archive)}  {archive.name}\n", encoding="ascii")
    curl = tools / "curl"
    curl.write_text("""#!/bin/sh
set -eu
while [ "$#" -gt 2 ]; do shift; done
case "$2" in
    "https://github.com/BatchRouter/McpWiz/releases/download/$MCPWIZ_TEST_TAG/"*)
        cp "$MCPWIZ_TEST_FILES/${2##*/}" "$1" ;;
    *) exit 2 ;;
esac
""", encoding="ascii")
    curl.chmod(0o755)
    env = dict(os.environ, HOME=str(workspace), PATH=str(tools) + os.pathsep + os.environ["PATH"],
               MCPWIZ_TEST_FILES=str(downloads), MCPWIZ_TEST_TAG=f"v{version}")
    env.pop("XDG_BIN_HOME", None)
    subprocess.run(["sh", os.environ["APP_INSTALL_SH"], f"v{version}"], env=env, check=True, timeout=30)
    for name in ("mwz", "mcpwiz"):
        installed = workspace / ".local/bin" / name
        run_version(installed, version)
        check_stdio([installed, "--root", workspace])


def check_backends(binary, workspace):
    """The official MCP client calls the released Wiz tools through this server."""
    place = workspace / "client"
    venv.create(place, with_pip=True)
    python = place / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
    # Intel Macs compile cryptography and its Rust dependencies from source.
    install_timeout = 900 if sys.platform == "darwin" and platform.machine() == "x86_64" else 240
    subprocess.run(
        [python, "-m", "pip", "install", "-q", "-r", ROOT / "tests/e2e/requirements.txt"],
        check=True, timeout=install_timeout,
    )
    subprocess.run([python, "-B", ROOT / "tests/e2e/stdio_release_smoke.py", "--mcpwiz", binary], cwd=ROOT, check=True, timeout=300)


def main():
    archive, version = Path(sys.argv[1]).resolve(), manifest_version()
    with TemporaryDirectory(prefix="mcpwiz-package-", ignore_cleanup_errors=True) as temp_dir:
        workspace = Path(temp_dir).resolve()
        shutil.unpack_archive(archive, workspace, **({"filter": "data"} if tarfile.is_tarfile(archive) else {}))
        root = workspace / "approved root"
        root.mkdir()
        for name in ("mcpwiz", "mwz"):
            binary = workspace / (name + ".exe" * (os.name == "nt"))
            run_version(binary, version)
            check_help(binary)
            check_stdio([binary, "--root", root])
        if sys.platform == "linux":
            window = Path(os.environ["BUILDWIZ"], "linux/window.sh")
            subprocess.run(["bash", window, "^McpWiz$", binary, "desktop", "--root", root], check=True, timeout=120)
        if os.name != "nt":
            check_default_folder(archive, version, workspace)
        # Some of the Wiz tools have no release for Windows and Linux on ARM.
        if sys.platform == "darwin" or platform.machine() in ("x86_64", "AMD64"):
            check_backends(binary, workspace)


if __name__ == "__main__":
    main()
