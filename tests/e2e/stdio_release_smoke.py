"""Verify McpWiz over stdio with the official SDK and checksum-pinned Wiz CLIs."""

import argparse
import asyncio
import csv
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
import zipfile
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from importlib.metadata import version
from pathlib import Path
from urllib.request import urlopen

from mcp import Client, StdioServerParameters
from mcp.shared.exceptions import MCPError
from mcp.types import INVALID_PARAMS


RELEASE_PINS = json.loads(Path(__file__).with_name("release_pins.json").read_text(encoding="utf-8"))
PROJECTS = {
    name.lower(): name
    for name in (
        "ApiWiz", "BenchWiz", "CopyWiz", "CoreWiz", "DesignWiz", "DiskWiz", "DocWiz", "ExeWiz",
        "FileWiz", "GrepWiz", "HashWiz", "KeyWiz", "McpWiz", "SearchWiz", "ShellWiz",
        "SpaceWiz", "StartWiz", "TaskWiz", "WatchWiz", "ZipWiz",
    )
}
TARGETS = {
    ("Windows", "x86_64"): "windows-x64",
    ("Linux", "x86_64"): "linux-x64",
    ("Darwin", "arm64"): "macos-arm64",
    ("Darwin", "x86_64"): "macos-x64",
}
READ_TOOLS = {
    "exewiz_inspect",
    "exewiz_test",
    "wiz_status", "wiz_guide", "startwiz_plan", "spacewiz_scan", "searchwiz_search",
    "zipwiz_list", "zipwiz_test", "copywiz_sync_preview", "grepwiz_search", "hashwiz_hash",
    "watchwiz_watch", "diskwiz_plan", "benchwiz_read_report",
}
WRITE_TOOLS = {"copywiz_copy", "zipwiz_create", "zipwiz_extract", "benchwiz_io"}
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
        [binary, *arguments], env=env, stdin=subprocess.DEVNULL, capture_output=True, timeout=30
    )
    assert result.returncode == 0, (binary, arguments, result.returncode, result.stderr.decode("utf-8", "replace"))
    return result.stdout.decode("utf-8").strip()


def install_releases(base, target_platform, env):
    def install(entry):
        project, release = entry
        pin = release["files"][target_platform]
        asset, checksum = pin["asset"], pin["sha256"]
        tag = release["version"]
        command = release["command"] + (".exe" if os.name == "nt" else "")
        url = f"https://github.com/BatchRouter/{project}/releases/download/v{tag}/{asset}"
        download = base / asset
        with urlopen(url, timeout=60) as source, download.open("wb") as target:
            shutil.copyfileobj(source, target)
        assert digest(download) == checksum, f"SHA-256 mismatch for {asset}"
        destination = base / project
        if asset.endswith(".zip"):
            with zipfile.ZipFile(download) as package:
                package.extractall(destination)
        elif asset.endswith(".tar.gz"):
            with tarfile.open(download) as package:
                package.extractall(destination, filter="data")
        else:
            # StartWiz ships the picker as a standalone platform executable.
            destination.mkdir()
            binary = destination / command
            shutil.copyfile(download, binary)
            if os.name != "nt":
                binary.chmod(0o755)
        (binary,) = destination.rglob(command)
        reported_version = cli(binary, "--version", env=env)
        assert reported_version.split()[-1] == tag, reported_version
        print(f"PASS {asset} SHA-256 {checksum} ({reported_version})", flush=True)
        return project.lower(), binary

    with ThreadPoolExecutor(max_workers=3) as pool:
        return dict(pool.map(install, RELEASE_PINS.items()))


def make_directory_link(target, link):
    if os.name == "nt":
        from _winapi import CreateJunction

        CreateJunction(str(target), str(link))
    else:
        link.symlink_to(target, target_is_directory=True)


def connect(binary, root, env, cwd, *, write=False, overrides=None, api_urls=(), mode="auto"):
    args = ["--root", str(root)]
    if write:
        args.append("--allow-write")
    if overrides:
        for name, executable in overrides.items():
            args.extend([f"--{name}", str(executable)])
    for url in api_urls:
        args.extend(["--api-url", url])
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


def check_operations(status, tools):
    """The discovery view must map every enabled tool to exactly one project."""
    found = []
    for key, project in status["projects"].items():
        assert project["guide_only"] is (key in {"corewiz", "designwiz", "docwiz"}), key
        for operation in project["operations"]:
            name = operation["name"]
            assert name.split("_", 1)[0] == ("wiz" if key == "mcpwiz" else key), name
            builtin = key == "mcpwiz" or name in {"benchwiz_read_report", "copywiz_sync_preview"}
            assert operation["configured"] is (builtin or project["available"]), name
            found.append(name)
    assert sorted(found) == sorted(tools) == sorted(status["tools"]), found


async def check_status(client, *, write, available):
    status = await call(client, "wiz_status", {})
    assert status["allow_write"] is write, status
    assert status["allow_desktop"] is False, status
    assert status["allowed_api_endpoints"] == 0, status
    assert set(status["tools"]) == READ_TOOLS | (WRITE_TOOLS if write else set()), status
    check_operations(status, await tool_names(client))
    projects = status["projects"]
    assert set(projects) == PROJECTS.keys(), status
    for key, project in PROJECTS.items():
        assert projects[key]["repository"] == f"https://github.com/BatchRouter/{project}", status
    for project in RELEASE_PINS:
        assert projects[project.lower()]["available"] is available, status
    assert projects["startwiz"]["website"] == "https://batchrouter.github.io/StartWiz/", status
    assert projects["corewiz"]["research"] == "https://batchrouter.github.io/CoreWiz/#research", status


async def check_search_kinds(client, root):
    fixture = root / "search-kinds"
    fixture.mkdir()
    (fixture / "mcpwiz-kind-match").mkdir()
    (fixture / "mcpwiz-kind-match.txt").write_text("file fixture", encoding="utf-8")
    query = {"path": "search-kinds", "query": "mcpwiz-kind-match", "limit": 1}
    for kind, filename, reported_kind in (
        ("file", "mcpwiz-kind-match.txt", "file"),
        ("folder", "mcpwiz-kind-match", "directory"),
    ):
        result = await call(client, "searchwiz_search", {**query, "kind": kind})
        assert result["results"] == [
            {"path": f"search-kinds/{filename}", "kind": reported_kind}
        ], result
    await rejected(client, "searchwiz_search", {**query, "kind": "device"})
    print("PASS SearchWiz file and folder filtering constrains the one-result limit")


async def check_installer_guides(client):
    inventory = Path(__file__).resolve().parents[2] / "docs/installers.tsv"
    expected = {name: [] for name in PROJECTS.values()}
    with inventory.open(encoding="utf-8") as file:
        for row in csv.DictReader(file, delimiter="\t"):
            expected[row["product"]].append({
                "release": row["release"], "channel": row["channel"], "kind": row["kind"],
                "targets": row["targets"].split(","), "file": row["file"], "bytes": int(row["bytes"]),
                "sha256": row["sha256"], "source_release": row["source"],
                "published_setup": row["kind"] == "Setup",
            })
    for name, packages in expected.items():
        guide = await call(client, "wiz_guide", {"project": name.lower(), "include_installers": True})
        assert guide["installers"] == {"snapshot": "2026-12-21", "packages": packages}, name
    await rejected(client, "wiz_guide", {"project": "GrepWiz", "include_installers": "false"})
    await rejected(client, "wiz_guide", {"project": "GrepWiz", "include_installers": True, "install": True})
    print("PASS installer guides match every reviewed release and reject extra actions")


async def check_read_tools(client, backends, env, root):
    # Create all input data before comparing the workspace for unintended writes.
    sync_directory = root / "sync-destination"
    sync_directory.mkdir()
    (sync_directory / "keep.txt").write_bytes(b"destination-only")
    watched = root / "watched"
    watched.mkdir()
    report = cli(
        backends["benchwiz"], "io", "--directory", str(root), "--size-mib", "1",
        "--warmup", "0", "--repeat", "1", "--json", env=env,
    )
    (root / "report.json").write_text(report, encoding="utf-8")
    before = snapshot(root)

    guide = await call(client, "wiz_guide", {"project": "McpWiz"})
    assert guide["name"] == "McpWiz" and "installers" not in guide, guide
    await check_installer_guides(client)
    assert guide["guide"] == "https://batchrouter.github.io/DocWiz/mcpwiz/", guide
    assert guide["repository"] == "https://github.com/BatchRouter/McpWiz", guide
    await rejected(client, "wiz_guide", {"project": "missing-wiz"})
    plan = await call(client, "startwiz_plan", {"tools": []})
    assert plan["plan"].strip() == cli(backends["startwiz"], "--dry-run", env=env), plan
    selected = await call(client, "startwiz_plan", {"tools": ["ZipWiz"]})
    assert selected["plan"].strip() == cli(backends["startwiz"], "--dry-run", "ZipWiz", env=env), selected
    await rejected(client, "startwiz_plan", {"tools": ["--plain"]})
    print("PASS Wiz guide discovery and noninteractive StartWiz installation previews")

    text = "fixtures/nested/résumé β.txt"
    grep = {"pattern": "mcpwiz synthetic", "path": "fixtures", "ignore_case": True}
    found = await call(client, "grepwiz_search", {**grep, "limit": 1})
    (match,) = found["matches"]
    assert match["path"] == text and match["line_number"] == 1, match
    assert match["text"] == FIXTURES["nested/résumé β.txt"].decode().strip(), match
    assert found["limit_reached"] and not match["text_truncated"], found
    absent = await call(client, "grepwiz_search", {**grep, "pattern": "fixture-missing"})
    assert absent["matches"] == [] and not absent["limit_reached"], absent
    await rejected(client, "grepwiz_search", {**grep, "path": "../outside"})
    hashed = await call(client, "hashwiz_hash", {"paths": [text], "algorithm": "sha256"})
    assert hashed["algorithm"] == "sha256", hashed
    assert hashed["files"] == [{
        "path": text,
        "size": len(FIXTURES["nested/résumé β.txt"]),
        "digest": digest(root / text),
    }], hashed
    await rejected(client, "hashwiz_hash", {"paths": ["../outside/mcpwiz-check-outside.bin"]})
    await rejected(client, "hashwiz_hash", {"paths": ["fixtures"]})
    print("PASS GrepWiz matches, empty results and HashWiz SHA-256 with workspace fences")

    disk = {"image_size_bytes": 32 * 1024**2, "operations": [{
        "kind": "create", "start_bytes": 1024**2, "size_bytes": 8 * 1024**2, "name": "Data",
    }]}
    geometry = await call(client, "diskwiz_plan", disk)
    assert geometry["target"] == "image" and geometry["original"]["partitions"] == [], geometry
    (partition,) = geometry["projected"]["partitions"]
    assert partition["name"] == "Data" and partition["size_bytes"] == 8 * 1024**2, geometry
    await rejected(client, "diskwiz_plan", {**disk, "image_size_bytes": 1})
    await rejected(client, "diskwiz_plan", {**disk, "output": "../outside/disk.img"})
    actual = await call(client, "benchwiz_read_report", {"path": "report.json"})
    assert actual["report"] == json.loads(report), actual
    await rejected(client, "benchwiz_read_report", {"path": text})
    await rejected(client, "benchwiz_read_report", {"path": "../outside/report.json"})
    print("PASS DiskWiz virtual plan and real BenchWiz report read")

    paths = {"source": "fixtures", "destination": "sync-destination"}
    preview = await call(client, "copywiz_sync_preview", paths)
    assert preview["plan"]["files_to_copy"] == len(FIXTURES), preview
    assert preview["plan"]["dry_run"] and preview["plan"]["files_copied"] == 0, preview
    await rejected(client, "copywiz_sync_preview", {**paths, "destination": "fixtures/nested"})
    await rejected(client, "copywiz_sync_preview", {**paths, "destination": "../outside"})
    assert snapshot(root) == before, "A read-only call changed workspace files"
    print("PASS CopyWiz sync preview, zero destination changes and overlap rejection")

    await rejected(client, "watchwiz_watch", {"path": "watched", "timeout_ms": 5001})
    await rejected(client, "watchwiz_watch", {"path": "../outside"})
    no_events = await call(client, "watchwiz_watch", {"path": "watched", "timeout_ms": 200})
    assert no_events["events"] == [] and not no_events["limit_reached"], no_events
    async with asyncio.TaskGroup() as task_group:
        pending = task_group.create_task(call(client, "watchwiz_watch", {
            "path": "watched", "timeout_ms": 3000, "max_events": 100,
        }))
        for index in range(10):
            await asyncio.sleep(0.2)
            if pending.done():
                break
            (watched / "change.txt").write_text(str(index), encoding="utf-8")
    events = pending.result()
    paths = {path for event in events["events"] for path in event["paths"]}
    assert "watched/change.txt" in paths and paths <= {"watched", "watched/change.txt"}, events
    print("PASS WatchWiz empty expiry, bounded local events and path rejection")


async def check_http(binary, backends, env, empty_path, root):
    body = b'{"ok":true}'
    requests = []

    class FixtureEndpoint(BaseHTTPRequestHandler):
        def do_GET(self):
            requests.append(self.path)
            if self.path == "/redirect":
                self.send_response(302)
                self.send_header("Location", "/unapproved")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Set-Cookie", "fixture=discard")
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, _format, *_args):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), FixtureEndpoint) as endpoint:
        origin = f"http://127.0.0.1:{endpoint.server_port}"
        allowed = (f"{origin}/health", f"{origin}/redirect")
        worker = threading.Thread(target=endpoint.serve_forever)
        worker.start()
        try:
            async with connect(
                binary, root, env, empty_path,
                overrides={"apiwiz": backends["apiwiz"]}, api_urls=allowed,
            ) as client:
                assert await tool_names(client) == READ_TOOLS | {"apiwiz_get"}
                check_operations(await call(client, "wiz_status", {}), await tool_names(client))
                actual = await call(client, "apiwiz_get", {"url": allowed[0]})
                assert actual["status"] == 200 and actual["body"] == body.decode(), actual
                assert actual["body_bytes"] == len(body) and not actual["truncated"], actual
                assert "headers" not in actual and "body_base64" not in actual, actual
                await rejected(client, "apiwiz_get", {"url": f"{allowed[0]}?private=value"})
                await rejected(client, "apiwiz_get", {"url": allowed[0], "headers": {"X-Unsafe": "1"}})
                redirect = await call(client, "apiwiz_get", {"url": allowed[1]})
                assert redirect["status"] == 302, redirect
            assert requests == ["/health", "/redirect"], requests
        finally:
            endpoint.shutdown()
            worker.join()
    print("PASS ApiWiz exact URL opt-in, sanitized result and redirects disabled")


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
        await rejected(client, "benchwiz_io", {"size_mib": 1, "repeat": 1, "warmup": 0}, hidden=True)
        await rejected(client, "apiwiz_get", {"url": "http://127.0.0.1:1/"}, hidden=True)
        for path in (str(outside), "../outside", "fixtures/outside-link"):
            await rejected(client, "spacewiz_scan", {"path": path})
            await rejected(client, "searchwiz_search", {**query, "path": path})
        # A link in the folder does not stop the search, and the file behind it stays out.
        found = await call(client, "grepwiz_search", {"pattern": "synthetic", "path": "fixtures"})
        assert [match["path"] for match in found["matches"]] == ["fixtures/nested/résumé β.txt"], found
        await rejected(client, "grepwiz_search", {"pattern": "synthetic", "path": "fixtures/outside-link"})
        await rejected(client, "hashwiz_hash", {"paths": ["fixtures/outside-link/mcpwiz-check-outside.bin"]})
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

        for extension in ("zip", "7z", "tar.gz"):
            archive = f"portable.{extension}"
            portable = {"archive": archive, "inputs": ["copied"]}
            assert (await call(client, "zipwiz_create", portable))["created"]
            listing = await call(client, "zipwiz_list", {"archive": archive})
            files = {entry["name"]: entry["size"] for entry in listing["entries"] if not entry["is_dir"]}
            assert files == {f"copied/{name}": len(data) for name, data in FIXTURES.items()}, listing
            assert (await call(client, "zipwiz_test", {"archive": archive}))["verified"]
            output = f"restored-{extension}"
            assert (await call(client, "zipwiz_extract", {"archive": archive, "destination": output}))["extracted"]
            assert snapshot(root / output / "copied") == snapshot(fixtures)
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
        before = snapshot(root)
        options = {"size_mib": 1, "repeat": 1, "warmup": 0}
        benchmark = await call(client, "benchwiz_io", options)
        assert benchmark["mode"] == "io" and len(benchmark["benchmarks"]) == 2, benchmark
        assert benchmark["repeat"] == 1 and benchmark["warmup"] == 0, benchmark
        for sample in benchmark["benchmarks"]:
            assert sample["bytes_per_sample"] == 1024**2 and len(sample["samples_ns"]) == 1, sample
        await rejected(client, "benchwiz_io", {**options, "size_mib": 65})
        await rejected(client, "benchwiz_io", {**options, "directory": "../outside"})
        assert snapshot(root) == before and snapshot(outside) == outside_before
    print("PASS MCP 2025-11-25, copy, ZWZ/ZIP/7Z/TAR.GZ round trips and write-gated BenchWiz I/O")

    async with connect(binary, root, with_backends, empty_path) as client:
        listing = await call(client, "zipwiz_list", {"archive": "bundle.zwz"})
        files = {entry["name"]: entry["size"] for entry in listing["entries"] if not entry["is_dir"]}
        assert files == {f"copied/{name}": len(data) for name, data in FIXTURES.items()}, listing
        assert (await call(client, "zipwiz_test", {"archive": "bundle.zwz"}))["verified"]
        print("PASS archive listing and integrity check in read-only mode")
        await check_search_kinds(client, root)
        await check_read_tools(client, backends, env, root)

    await check_http(binary, backends, env, empty_path, root)

    async with connect(binary, root, env, empty_path, write=True) as client:
        assert await tool_names(client) == READ_TOOLS | WRITE_TOOLS
        await check_status(client, write=True, available=False)
        await call(client, "copywiz_sync_preview", {"source": "fixtures/nested", "destination": "sync-destination"})
        shutil.copyfile(backends["exewiz"].parent / "Orbit.ewz", root / "example.ewz")
        for tool in ("exewiz_inspect", "exewiz_test"):
            await rejected(client, tool, {"path": "example.ewz"}, reason="ExeWiz executable unavailable")
        await rejected(client, "spacewiz_scan", {"path": "fixtures"}, reason="SpaceWiz executable unavailable")
        await rejected(client, "searchwiz_search", {"query": "mcpwiz-check"}, reason="SearchWiz executable unavailable")
        await rejected(
            client,
            "copywiz_copy",
            {"source": "fixtures", "destination": "absent-copy"},
            reason="CopyWiz executable unavailable",
        )
        await rejected(client, "zipwiz_list", {"archive": "bundle.zwz"}, reason="ZipWiz executable unavailable")
        await rejected(client, "startwiz_plan", {"tools": []}, reason="StartWiz executable unavailable")
        await rejected(client, "hashwiz_hash", {"paths": ["fixtures/mcpwiz-check-in-scope.bin"]},
                       reason="HashWiz executable unavailable")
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
    if target not in TARGETS:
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
        backends = install_releases(installs, TARGETS[target], env)
        print(f"Testing {cli(binary, '--version', env=env)} with MCP Python SDK {version('mcp')}", flush=True)
        asyncio.run(exercise(binary, backends, env, empty_path, root, outside, default_state))
        subprocess.run(
            [sys.executable, "-B", Path(__file__).with_name("package_and_process.py"),
             binary, backends["exewiz"], backends["taskwiz"], backends["exewiz"].parent / "Orbit.ewz"],
            check=True, timeout=120,
        )


if __name__ == "__main__":
    main()
