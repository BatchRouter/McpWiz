"""Verify McpWiz over stdio with the official SDK and checksum-pinned Wiz CLIs."""

import argparse
import asyncio
import hashlib
import json
import os
import platform
import shutil
import subprocess
import tarfile
import tempfile
import zipfile
from importlib.metadata import version
from pathlib import Path
from urllib.request import urlopen

from mcp import Client, StdioServerParameters
from mcp.shared.exceptions import MCPError
from mcp.types import INVALID_PARAMS


VERSIONS = {
    "spacewiz": "0.5.0",
    "searchwiz": "0.3.1",
    "copywiz": "0.3.0",
    "zipwiz": "0.1.0",
}
PROJECTS = {
    "spacewiz": ("SpaceWiz", "spacewiz-scan"),
    "searchwiz": ("SearchWiz", "searchwiz-cli"),
    "copywiz": ("CopyWiz", "copywiz"),
    "zipwiz": ("ZipWiz", "zwz"),
}
ASSETS = {
    ("Windows", "x86_64"): {
        "spacewiz": (
            "spacewiz-x86_64-pc-windows-msvc.zip",
            "d730f1d162e56281207482d38287437fb81631b356a432da5ef39537e79659a4",
        ),
        "searchwiz": (
            "searchwiz-windows-x64-portable.zip",
            "558966252e42c7d973efe2d1393add4097edad495bcb0f716f531f8192c74ea1",
        ),
        "copywiz": (
            "copywiz-windows-x64.zip",
            "4ddbe0a846863172f00520349de0451362b2bd7d7c0e56c0c0ebcdfca17cff1a",
        ),
        "zipwiz": (
            "zipwiz-windows-x64-cli.zip",
            "6fd02af5c1a8e60732cc48d74ae2aa89ed02430ef9d7c05ece002cf406b1ec09",
        ),
    },
    ("Linux", "x86_64"): {
        "spacewiz": (
            "spacewiz-x86_64-unknown-linux-gnu.tar.gz",
            "18099718f4abacd31dfca66997ffdb020f32247f7059a4d152f4fdc1fc49743d",
        ),
        "searchwiz": (
            "searchwiz-linux-x64.tar.gz",
            "07e96f130e2209d988b432306ce1db211fa01d148fe7320f24ab78a6c8b8ab38",
        ),
        "copywiz": (
            "copywiz-linux-x64.tar.gz",
            "25e279eb1caf0f72a01bf16aac0950748f9ad5c9ba3a00fe606e27b47b28ea02",
        ),
        "zipwiz": (
            "zipwiz-linux-x64-cli.tar.gz",
            "61a760e5742297e6183dc22834420fd2f3eefa7fb809cade9f246a58a014d717",
        ),
    },
    ("Darwin", "arm64"): {
        "spacewiz": (
            "spacewiz-aarch64-apple-darwin.tar.gz",
            "a5c6a2dedb9a06a0c909cfe8d0e0f6a986359d6b460f76d4a08e77106a24a368",
        ),
        "searchwiz": (
            "searchwiz-macos-apple-silicon.tar.gz",
            "c1ecf96ce427c348c765450c4b723fe3e8f9530cf17b02d08be4d572a97c8603",
        ),
        "copywiz": (
            "copywiz-macos-apple-silicon.tar.gz",
            "12c1c5298cf0105a017795e539ee4d15ed58add01f74a96ab9ecfd9de9a9d48e",
        ),
        "zipwiz": (
            "zipwiz-macos-apple-silicon-cli.tar.gz",
            "1ee846140bde7ea1c95f5b1ef5b61ba3071bb7fa7712e7e06ec8e34046ac657b",
        ),
    },
    ("Darwin", "x86_64"): {
        "spacewiz": (
            "spacewiz-x86_64-apple-darwin.tar.gz",
            "3c02ac1b7481918a569d69d0ba03abf00d34ae4d81b0e6da37313c938ef052f5",
        ),
        "searchwiz": (
            "searchwiz-macos-intel.tar.gz",
            "4b43d38eb2a5489b58e474a2199d98bc6255c78b77a2c8a3ec90fccb884f3c6e",
        ),
        "copywiz": (
            "copywiz-macos-intel.tar.gz",
            "70689cc83f3616865d4369a1682a795abbd257ace4ac9d9d896946e9d81c498c",
        ),
        "zipwiz": (
            "zipwiz-macos-intel-cli.tar.gz",
            "02ba5f1e913f6f30533fe5e7fd3d00560e87fd8e49a464b3f68f45acfc30764f",
        ),
    },
}
READ_TOOLS = {"wiz_status", "spacewiz_scan", "searchwiz_search", "zipwiz_list", "zipwiz_test"}
WRITE_TOOLS = {"copywiz_copy", "zipwiz_create", "zipwiz_extract"}
FIXTURES = {
    "mcpwiz-check-in-scope.bin": bytes(range(256)),
    "nested/résumé β.txt": "McpWiz synthetic fixture\n".encode(),
}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def snapshot(path):
    return {item.relative_to(path).as_posix(): digest(item) for item in path.rglob("*") if item.is_file()}


def cli(binary, *arguments, env):
    result = subprocess.run(
        [binary, *arguments], env=env, capture_output=True, check=True, timeout=30
    )
    return result.stdout.decode("utf-8").strip()


def install_releases(base, assets, env):
    backends = {}
    for key, (project, command) in PROJECTS.items():
        asset, checksum = assets[key]
        version = VERSIONS[key]
        url = f"https://github.com/BatchRouter/{project}/releases/download/v{version}/{asset}"
        download = base / asset
        with urlopen(url, timeout=60) as source, download.open("wb") as target:
            shutil.copyfileobj(source, target)
        assert digest(download) == checksum, f"SHA-256 mismatch for {asset}"
        destination = base / project
        if asset.endswith(".zip"):
            with zipfile.ZipFile(download) as package:
                package.extractall(destination)
            command += ".exe"
        else:
            with tarfile.open(download) as package:
                package.extractall(destination, filter="data")
        (binary,) = destination.rglob(command)
        reported_version = cli(binary, "--version", env=env)
        assert reported_version.split()[-1] == version, reported_version
        backends[key] = binary
        print(f"PASS {asset} SHA-256 {checksum} ({reported_version})", flush=True)
    return backends


def make_directory_link(target, link):
    if os.name == "nt":
        from _winapi import CreateJunction

        CreateJunction(str(target), str(link))
    else:
        link.symlink_to(target, target_is_directory=True)


def connect(binary, root, env, cwd, *, write=False, overrides=None, mode="auto"):
    args = ["--root", str(root)]
    if write:
        args.append("--allow-write")
    if overrides:
        for name, executable in overrides.items():
            args.extend([f"--{name}", str(executable)])
    return Client(
        StdioServerParameters(command=str(binary), args=args, env=env, cwd=str(cwd)),
        mode=mode,
        read_timeout_seconds=45,
    )


async def tool_names(client):
    return {tool.name for tool in (await client.list_tools()).tools}


async def call(client, name, arguments):
    result = await client.call_tool(name, arguments)
    assert not result.is_error, (name, result.content)
    assert isinstance(result.structured_content, dict), name
    (fallback,) = result.content
    assert json.loads(fallback.text) == result.structured_content, name
    return result.structured_content


async def rejected(client, name, arguments, *, hidden=False, reason=None):
    try:
        result = await client.call_tool(name, arguments)
    except MCPError as error:
        assert hidden and error.code == INVALID_PARAMS, (name, error)
    else:
        assert result.is_error and result.content, (name, result)
        if reason:
            assert reason in result.content[0].text, (name, result.content)


async def check_status(client, *, write, available):
    status = await call(client, "wiz_status", {})
    assert status["allow_write"] is write, status
    projects = status["projects"]
    assert set(projects) == PROJECTS.keys() | {"startwiz", "corewiz"}, status
    for key, (project, _) in PROJECTS.items():
        assert projects[key]["available"] is available, status
        assert projects[key]["repository"] == f"https://github.com/BatchRouter/{project}", status
    assert projects["startwiz"]["website"] == "https://batchrouter.github.io/StartWiz/", status
    assert projects["corewiz"]["research"] == "https://batchrouter.github.io/CoreWiz/#research", status


async def exercise(binary, backends, env, empty_path, root, outside, default_state):
    fixtures = root / "fixtures"
    for name, data in FIXTURES.items():
        path = fixtures / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    outside_file = outside / "mcpwiz-check-outside.bin"
    outside_file.write_bytes(b"synthetic outside marker")
    outside_before = snapshot(outside)

    searchwiz = backends["searchwiz"]
    cli(searchwiz, "--json", "index", "--", str(outside), env=env)
    default_results = json.loads(cli(searchwiz, "--json", "search", "--", "mcpwiz-check", env=env))
    assert [Path(item["path"]) for item in default_results["results"]] == [outside_file]
    assert default_state.is_dir(), "SearchWiz did not use the isolated default state directory"
    default_before = snapshot(default_state)
    assert default_before, "The synthetic default SearchWiz index is empty"

    link = fixtures / "outside-link"
    make_directory_link(outside, link)
    with_backends = {**env, "PATH": os.pathsep.join(str(path.parent) for path in backends.values())}
    async with connect(binary, root, with_backends, empty_path) as client:
        assert client.protocol_version == "2026-07-28", client.protocol_version
        assert await tool_names(client) == READ_TOOLS
        await check_status(client, write=False, available=True)
        scan = await call(client, "spacewiz_scan", {"path": "fixtures", "threads": 1})
        assert scan["path"] == "fixtures" and scan["complete"], scan
        assert scan["files"] == len(FIXTURES) and scan["directories"] == 2, scan
        assert scan["apparent_bytes"] == sum(map(len, FIXTURES.values())), scan
        assert scan["links_skipped"] == 1, scan

        query = {"path": "fixtures", "query": "mcpwiz-check", "limit": 10}
        search = await call(client, "searchwiz_search", query)
        found = [entry["path"].replace("\\", "/") for entry in search["results"]]
        assert found == ["fixtures/mcpwiz-check-in-scope.bin"], search
        fresh_file = fixtures / "mcpwiz-check-fresh.bin"
        fresh_file.write_bytes(b"fresh")
        fresh = await call(client, "searchwiz_search", {**query, "query": fresh_file.name})
        assert [Path(entry["path"]).name for entry in fresh["results"]] == [fresh_file.name], fresh
        fresh_file.unlink()
        assert snapshot(default_state) == default_before, "McpWiz changed SearchWiz's default index"

        await rejected(client, "zipwiz_create", {"archive": "blocked.zwz", "inputs": ["fixtures"]}, hidden=True)
        for path in (str(outside), "../outside", "fixtures/outside-link"):
            await rejected(client, "spacewiz_scan", {"path": path})
            await rejected(client, "searchwiz_search", {**query, "path": path})
        assert not (root / "blocked.zwz").exists()
    if os.name == "nt":
        link.rmdir()
    else:
        link.unlink()
    print("PASS MCP 2026-07-28 discovery, PATH lookup, read-only calls, scan totals and isolated fresh search")

    async with connect(binary, root, env, empty_path, write=True, overrides=backends, mode="legacy") as client:
        assert client.protocol_version == "2025-11-25", client.protocol_version
        assert await tool_names(client) == READ_TOOLS | WRITE_TOOLS
        await check_status(client, write=True, available=True)
        copied = await call(
            client, "copywiz_copy", {"source": "fixtures", "destination": "copied", "verify": True}
        )
        assert copied["verified"]
        assert snapshot(root / "copied") == snapshot(fixtures)
        args = {"archive": "bundle.zwz", "inputs": ["copied"], "preset": "quick"}
        assert (await call(client, "zipwiz_create", args))["created"]
        archive_before = digest(root / "bundle.zwz")
        assert (await call(client, "zipwiz_test", {"archive": "bundle.zwz"}))["verified"]
        destination = {"archive": "bundle.zwz", "destination": "restored"}
        assert (await call(client, "zipwiz_extract", destination))["extracted"]
        assert snapshot(root / "restored" / "copied") == snapshot(fixtures)

        portable = {"archive": "portable.zip", "inputs": ["copied"]}
        assert (await call(client, "zipwiz_create", portable))["created"]
        assert (await call(client, "zipwiz_test", {"archive": "portable.zip"}))["verified"]
        await rejected(client, "zipwiz_create", {**args, "archive": "bad.zwz", "preset": "invalid"})
        assert not (root / "bad.zwz").exists()

        await rejected(client, "copywiz_copy", {"source": "fixtures", "destination": "copied"})
        await rejected(client, "copywiz_copy", {"source": "fixtures", "destination": "../outside/new"})
        await rejected(client, "zipwiz_create", args)
        await rejected(client, "zipwiz_create", {**args, "archive": "../outside/new.zwz"})
        await rejected(client, "zipwiz_extract", destination)
        await rejected(client, "zipwiz_extract", {**destination, "destination": "../outside/new"})
        if (root / "Fixtures").is_dir():
            await rejected(client, "copywiz_copy", {"source": "Fixtures", "destination": "fixtures/self"})
            await rejected(
                client, "zipwiz_create", {"inputs": ["Fixtures"], "archive": "fixtures/self.zwz"}
            )

        make_directory_link(outside, link)
        await rejected(client, "copywiz_copy", {"source": "fixtures", "destination": "copy-with-link"})
        await rejected(client, "zipwiz_create", {"archive": "link.zwz", "inputs": ["fixtures"]})
        await rejected(client, "zipwiz_extract", {**destination, "destination": "fixtures/outside-link/new"})
        if os.name == "nt":
            link.rmdir()
        else:
            link.unlink()

        assert digest(root / "bundle.zwz") == archive_before
        assert snapshot(outside) == outside_before, "A rejected operation changed an out-of-scope fixture"
    print("PASS MCP 2025-11-25 initialization, explicit backends, copy/archive round trip and write rejection")

    async with connect(binary, root, with_backends, empty_path) as client:
        listing = await call(client, "zipwiz_list", {"archive": "bundle.zwz"})
        files = {entry["name"]: entry["size"] for entry in listing["entries"] if not entry["is_dir"]}
        assert files == {f"copied/{name}": len(data) for name, data in FIXTURES.items()}, listing
        assert (await call(client, "zipwiz_test", {"archive": "bundle.zwz"}))["verified"]
    print("PASS archive listing and integrity check in read-only mode")

    async with connect(binary, root, env, empty_path, write=True) as client:
        assert await tool_names(client) == READ_TOOLS | WRITE_TOOLS
        await check_status(client, write=True, available=False)
        await rejected(client, "spacewiz_scan", {"path": "fixtures"}, reason="SpaceWiz executable unavailable")
        await rejected(client, "searchwiz_search", {"query": "mcpwiz-check"}, reason="SearchWiz executable unavailable")
        await rejected(
            client,
            "copywiz_copy",
            {"source": "fixtures", "destination": "absent-copy"},
            reason="CopyWiz executable unavailable",
        )
        await rejected(client, "zipwiz_list", {"archive": "bundle.zwz"}, reason="ZipWiz executable unavailable")
        assert not (root / "absent-copy").exists()
    print("PASS unavailable backend calls return tool errors with an isolated PATH")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mcpwiz", type=Path, required=True, help="path to the McpWiz CLI to test")
    binary = parser.parse_args().mcpwiz.resolve(strict=True)
    system = platform.system()
    machine = platform.machine().lower()
    architecture = {"amd64": "x86_64", "aarch64": "arm64"}.get(machine, machine)
    target = system, architecture
    if target not in ASSETS:
        parser.error("released backends are pinned for Windows x64, Linux x64, macOS Intel and Apple Silicon")

    with tempfile.TemporaryDirectory(prefix="mcpwiz-e2e-") as scratch:
        base = Path(scratch).resolve()
        root = base / "approved workspace"
        outside = base / "outside"
        profile = base / "profile"
        temp = base / "temp"
        empty_path = base / "empty-path"
        installs = base / "installs"
        for directory in (root, outside, profile, temp, empty_path, installs):
            directory.mkdir()
        env = {
            "PATH": str(empty_path),
            "HOME": str(profile),
            "USERPROFILE": str(profile),
            "APPDATA": str(profile),
            "LOCALAPPDATA": str(profile),
            "XDG_STATE_HOME": str(profile),
            "TMP": str(temp),
            "TEMP": str(temp),
            "TMPDIR": str(temp),
        }
        if os.name == "nt":
            env["SYSTEMROOT"] = os.environ["SYSTEMROOT"]
        # Service state naming intentionally preserves FindWiz's upgrade path.
        default_state = profile / {
            "Windows": "FindWiz",
            "Linux": "findwiz",
            "Darwin": "Library/Application Support/FindWiz",
        }[system]
        backends = install_releases(installs, ASSETS[target], env)
        print(f"Testing {cli(binary, '--version', env=env)} with MCP Python SDK {version('mcp')}", flush=True)
        asyncio.run(exercise(binary, backends, env, empty_path, root, outside, default_state))


if __name__ == "__main__":
    main()
