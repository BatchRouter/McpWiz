"""Installs a finished MCP Bundle like a host app does and lists its tools: mcpb.py <folder with the bundle>"""

import json
from pathlib import Path
import stat
import sys
from tempfile import TemporaryDirectory
import zipfile

from smoke import ROOT, check_stdio, manifest_version


READ_TOOLS = {
    "exewiz_inspect",
    "exewiz_test",
    "wiz_guide", "startwiz_plan", "grepwiz_search", "hashwiz_hash",
    "watchwiz_watch", "diskwiz_plan", "benchwiz_read_report", "copywiz_sync_preview",
    "wiz_status", "spacewiz_scan", "searchwiz_search", "zipwiz_list", "zipwiz_test"}
WRITE_TOOLS = {"benchwiz_io", "copywiz_copy", "zipwiz_create", "zipwiz_extract"}
CLIENT_PLATFORMS = {"win32": "win32", "darwin": "darwin", "linux": "linux"}
# Manifests pick a command per operating system, not per CPU. Windows uses the x64 build, which
# Windows 11 on ARM runs under emulation; launch.sh picks the macOS or Linux architecture.
PROGRAMS = {
    "server/x86_64-pc-windows-msvc/mcpwiz.exe",
    "server/x86_64-unknown-linux-gnu/mcpwiz",
    "server/aarch64-unknown-linux-gnu/mcpwiz",
    "server/x86_64-apple-darwin/mcpwiz",
    "server/aarch64-apple-darwin/mcpwiz",
}


def check_registry_entry(version):
    """server.json goes to the MCP Registry with the release, so its version has to be raised too."""
    entry = json.loads((ROOT / "server.json").read_text(encoding="utf-8"))
    url = f"https://github.com/BatchRouter/McpWiz/releases/download/v{version}/mcpwiz-{version}.mcpb"
    if entry["version"] != version or [package["identifier"] for package in entry["packages"]] != [url]:
        raise ValueError(f"server.json must describe McpWiz {version} and {url}")


def check_content(bundle):
    entries = {entry.filename: entry for entry in bundle.infolist()}
    documents = {str(Path(name).parent.as_posix()) + f"/{document}" for name in PROGRAMS
                 for document in ("THIRD-PARTY-NOTICES.txt", "RUST-COPYRIGHT.html")}
    runs = PROGRAMS | {"server/launch.sh"}
    if entries.keys() != runs | documents | {"manifest.json", "icon.png", "LICENSE"}:
        raise ValueError(f"Unexpected entries in the bundle: {sorted(entries)}")
    for name, entry in entries.items():
        mode = entry.external_attr >> 16
        if not stat.S_ISREG(mode) or (stat.S_IMODE(mode) == 0o755) != (name in runs):
            raise ValueError(f"Unexpected file type or mode for {name}")
    manifest = json.loads(bundle.read("manifest.json"))
    tools = [tool["name"] for tool in manifest["tools"]]
    if len(tools) != len(set(tools)) or set(tools) != READ_TOOLS | WRITE_TOOLS:
        raise ValueError(f"Bundle manifest tools differ from the server tools: {tools}")
    return manifest


def client_command(manifest, directory, workspace, allow_write):
    """Resolve mcp_config the way MCP Bundle hosts do for this platform."""
    config = dict(manifest["server"]["mcp_config"])
    override = config.get("platform_overrides", {}).get(CLIENT_PLATFORMS[sys.platform])
    if override:
        config["command"] = override.get("command", config["command"])
        config["args"] = override.get("args", config.get("args", []))
    values = {"__dirname": str(directory), "user_config.workspace": str(workspace),
              "user_config.allow_write": "true" if allow_write else "false"}

    def substitute(value):
        for key, replacement in values.items():
            value = value.replace("${" + key + "}", replacement)
        if "${" in value:
            raise ValueError(f"Unresolved bundle variable in {value!r}")
        return value

    return [substitute(config["command"]), *(substitute(arg) for arg in config.get("args", []))]


def main():
    version = manifest_version()
    check_registry_entry(version)
    path = Path(sys.argv[1]) / f"mcpwiz-{version}.mcpb"
    # Windows on ARM can hold an emulated x64 executable open briefly after it exits, so a failed
    # temporary-folder cleanup does not fail the check.
    with TemporaryDirectory(prefix="mcpwiz-bundle-", ignore_cleanup_errors=True) as temp_dir:
        directory = Path(temp_dir).resolve() / "extension"
        # zipfile drops Unix modes on extraction, which also exercises the launcher's chmod fallback.
        with zipfile.ZipFile(path) as bundle:
            manifest = check_content(bundle)
            bundle.extractall(directory)
        workspace = Path(temp_dir).resolve() / "approved root"
        workspace.mkdir()
        for allow_write, expected in ((False, READ_TOOLS), (True, READ_TOOLS | WRITE_TOOLS)):
            listed = check_stdio(client_command(manifest, directory, workspace, allow_write))
            if set(listed) != expected or len(listed) != len(expected):
                raise ValueError(f"Installed bundle listed {sorted(listed)} with allow_write={allow_write}")
            print(f"{path.name}: {len(listed)} tools with allow_write={str(allow_write).lower()}")


if __name__ == "__main__":
    main()
