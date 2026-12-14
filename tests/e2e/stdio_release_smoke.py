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
    "spacewiz": "0.6.0",
    "searchwiz": "0.4.0",
    "copywiz": "0.4.0",
    "zipwiz": "0.3.3",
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
            "74462685eb23a8df239c2a99c1319a49b6267f5133a32cb557d1a0aca705dbde",
        ),
        "searchwiz": (
            "searchwiz-windows-x64-portable.zip",
            "9acbaffeacf855c5a355e7744dc780cd302dbf4bd8632a3c237499910f7c396a",
        ),
        "copywiz": (
            "copywiz-windows-x64.zip",
            "cc33100c480411681c2e77b1e3aba7508b37edc1d5b1af9e654fbd06ddb45200",
        ),
        "zipwiz": (
            "zipwiz-windows-x64-cli.zip",
            "7f8750d3972c34beb379cc76ce38c24aa43d880a7f115a0b520155791593a424",
        ),
    },
    ("Linux", "x86_64"): {
        "spacewiz": (
            "spacewiz-x86_64-unknown-linux-gnu.tar.gz",
            "38d3e46b76158a4d39378fc9ca6b5d6fa3634f6237ba13536d0b909b56bc8f17",
        ),
        "searchwiz": (
            "searchwiz-linux-x64.tar.gz",
            "0cd6b4542d3e8aac2d91580ffd87cee578f1be298be56998d5c1dcd7e51d159f",
        ),
        "copywiz": (
            "copywiz-linux-x64.tar.gz",
            "e1b5a17eee4b771662db1689a6eccf63a2278d6fe8af0d1b59e973e44b47a8ca",
        ),
        "zipwiz": (
            "zipwiz-linux-x64-cli.tar.gz",
            "1602d138383f0bd285e44aa24e079368c69f824ebba8b3bf6a4bd22d790e9974",
        ),
    },
    ("Darwin", "arm64"): {
        "spacewiz": (
            "spacewiz-aarch64-apple-darwin.tar.gz",
            "6a41c07df1458edfba2565594c1b5190b1027a05bfe126f04a040891c5807a25",
        ),
        "searchwiz": (
            "searchwiz-macos-apple-silicon.tar.gz",
            "6407afb27fc8ad7f17b7bf6b9ea976336968811f94d824347a449449b32068be",
        ),
        "copywiz": (
            "copywiz-macos-apple-silicon.tar.gz",
            "c3955dff9c9de88196df63505a7bea0316aea0ac3477d25e3b2626074e309257",
        ),
        "zipwiz": (
            "zipwiz-macos-apple-silicon-cli.tar.gz",
            "2f1bba0c41df96e80e5726eaf39d1f12fc7d27e053894f13cfdab27adbf45dcc",
        ),
    },
    ("Darwin", "x86_64"): {
        "spacewiz": (
            "spacewiz-x86_64-apple-darwin.tar.gz",
            "1c2ca8dc5a1b16a278562933162852098993b543068e443e1e5f9e6935248b5b",
        ),
        "searchwiz": (
            "searchwiz-macos-intel.tar.gz",
            "dc530822a6ccd50881aa004d57011a83b556925f6ad02428f14777f2d339ae9e",
        ),
        "copywiz": (
            "copywiz-macos-intel.tar.gz",
            "7eb4f1fecdceb9cb005999fa9d1a3249826cd21f98cfb08710db0d67b31a2dad",
        ),
        "zipwiz": (
            "zipwiz-macos-intel-cli.tar.gz",
            "108e2e31dba23ff1ca62f984cad4a6c1e76a7b17f292dd5bf1738a98221e2917",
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
        binary = destination / command
        if not binary.is_file():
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
