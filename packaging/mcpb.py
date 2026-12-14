"""Build and check the McpWiz MCP Bundle (.mcpb) from the verified portable archives."""

import argparse
import json
from pathlib import Path
import stat
import subprocess
import sys
from tempfile import TemporaryDirectory
import zipfile

from release import (
    NOTICES, ROOT, RUST_COPYRIGHT, asset_name, binary_name, bundle_name, checked_contents, manifest_version,
)
from smoke import check_stdio


SOURCE = ROOT / "packaging/mcpb"
ICON = ROOT / "site/assets/mcpwiz.png"
# Manifests pick a command per operating system, not per CPU. Windows uses the x64 build, which
# Windows 11 on ARM runs under emulation; launch.sh picks the macOS or Linux architecture.
BUNDLED_TARGETS = (
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
)
READ_TOOLS = {
    "wiz_status", "spacewiz_scan", "searchwiz_search", "zipwiz_list", "zipwiz_test",
    "benchwiz_read_report",
}
# The manifest describes all supported tools. Discovery depends on installed backends.
OPTIONAL_READ_TOOLS = {"grepwiz_search", "hashwiz_hash", "watchwiz_watch", "copywiz_sync_preview"}
WRITE_TOOLS = {"copywiz_copy", "zipwiz_create", "zipwiz_extract"}
FIXED_TIME = (1980, 1, 1, 0, 0, 0)
CLIENT_PLATFORMS = {"win32": "win32", "darwin": "darwin", "linux": "linux"}


def load_manifest(body):
    manifest = json.loads(body)
    version = manifest_version()
    if manifest.get("name") != "mcpwiz" or manifest.get("version") != version:
        raise ValueError(f"packaging/mcpb/manifest.json must name mcpwiz {version}")
    tools = [tool["name"] for tool in manifest.get("tools", [])]
    if len(tools) != len(set(tools)) or set(tools) != READ_TOOLS | WRITE_TOOLS | OPTIONAL_READ_TOOLS:
        raise ValueError(f"Bundle manifest tools differ from the server tools: {tools}")
    return manifest


def bundle_payload(dist):
    """Map each bundle path to its bytes and Unix mode."""
    payload = {
        "manifest.json": ((SOURCE / "manifest.json").read_bytes(), 0o644),
        "icon.png": (ICON.read_bytes(), 0o644),
        "server/launch.sh": ((SOURCE / "launch.sh").read_bytes().replace(b"\r\n", b"\n"), 0o755),
    }
    load_manifest(payload["manifest.json"][0])
    version = manifest_version()
    for target in BUNDLED_TARGETS:
        contents = checked_contents(dist / asset_name(version, target), target)
        payload.setdefault("LICENSE", (contents["LICENSE"], 0o644))
        executable = binary_name(target)
        for name in (executable, NOTICES, RUST_COPYRIGHT):
            payload[f"server/{target}/{name}"] = (contents[name], 0o755 if name == executable else 0o644)
    return payload


def build_bundle(dist, output_dir):
    payload = bundle_payload(dist)
    output_dir.mkdir(parents=True, exist_ok=True)
    path = output_dir / bundle_name(manifest_version())
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as bundle:
        for name, (body, mode) in sorted(payload.items()):
            member = zipfile.ZipInfo(name, date_time=FIXED_TIME)
            member.create_system = 3
            member.external_attr = (stat.S_IFREG | mode) << 16
            bundle.writestr(member, body, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    return path


def checked_bundle(path, dist=None):
    """Check the entry list and modes, and when dist is given, that the binaries match the archives."""
    with zipfile.ZipFile(path) as bundle:
        entries = bundle.infolist()
        names = [entry.filename for entry in entries]
        expected = {"manifest.json", "icon.png", "LICENSE", "server/launch.sh"} | {
            f"server/{target}/{name}" for target in BUNDLED_TARGETS
            for name in (binary_name(target), NOTICES, RUST_COPYRIGHT)
        }
        if len(names) != len(set(names)) or set(names) != expected:
            raise ValueError(f"Unexpected entries in {path.name}: {sorted(names)}")
        executables = {"server/launch.sh"} | {f"server/{t}/{binary_name(t)}" for t in BUNDLED_TARGETS}
        for entry in entries:
            mode = entry.external_attr >> 16
            if not stat.S_ISREG(mode) or (stat.S_IMODE(mode) == 0o755) != (entry.filename in executables):
                raise ValueError(f"Unexpected file type or mode for {entry.filename} in {path.name}")
        contents = {entry.filename: bundle.read(entry) for entry in entries}
    load_manifest(contents["manifest.json"])
    if dist is not None:
        built = bundle_payload(dist)
        if any(contents[name] != body for name, (body, _) in built.items()):
            raise ValueError(f"{path.name} differs from the checked portable archives")
    return contents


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


def check_install(path):
    """Unpack the bundle like a host app and list the tools in read-only and write mode."""
    contents = checked_bundle(path)
    manifest = json.loads(contents["manifest.json"])
    # Windows on ARM can hold an emulated x64 executable open briefly after it exits, so a failed
    # temporary-folder cleanup does not fail the check.
    with TemporaryDirectory(prefix="mcpwiz-bundle-", ignore_cleanup_errors=True) as temp_dir:
        directory = Path(temp_dir).resolve() / "extension"
        # zipfile drops Unix modes on extraction, which also exercises the launcher's chmod fallback.
        with zipfile.ZipFile(path) as bundle:
            bundle.extractall(directory)
        workspace = Path(temp_dir).resolve() / "approved root"
        workspace.mkdir()
        for allow_write, expected in ((False, READ_TOOLS), (True, READ_TOOLS | WRITE_TOOLS)):
            command = client_command(manifest, directory, workspace, allow_write)
            listed = check_stdio(command)
            if set(listed) - OPTIONAL_READ_TOOLS != expected or len(listed) != len(set(listed)):
                raise ValueError(f"Installed bundle listed {sorted(listed)} with allow_write={allow_write}")
            print(f"{path.name}: {len(listed)} tools with allow_write={str(allow_write).lower()}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    build = commands.add_parser("build")
    build.add_argument("dist", type=Path, help="Directory with the portable archives")
    build.add_argument("--out", required=True, type=Path)
    check = commands.add_parser("check")
    check.add_argument("bundle", type=Path)
    args = parser.parse_args()
    if args.command == "build":
        path = build_bundle(args.dist, args.out)
        checked_bundle(path, args.dist)
        print(path.as_posix())
    else:
        if args.bundle.name != bundle_name(manifest_version()):
            parser.error("The bundle filename must match the Cargo version")
        check_install(args.bundle)


if __name__ == "__main__":
    main()
