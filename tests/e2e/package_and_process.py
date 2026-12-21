"""Run against the official MCP SDK, ExeWiz 0.5.1 and TaskWiz 0.1.0 using synthetic inputs."""
import asyncio
import shutil
import sys
import tempfile
from pathlib import Path

from mcp import Client, StdioServerParameters
from stdio_release_smoke import call, check_operations, make_directory_link, rejected, snapshot, tool_names


async def check(server, ewiz, twz, sample):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp) / "workspace"
        root.mkdir()
        nested = root / "nested space 雪"
        nested.mkdir()
        shutil.copyfile(sample, nested / "other.EWIZ")
        outside = Path(temp) / "outside"
        outside.mkdir()
        shutil.copyfile(sample, outside / "secret.ewz")
        make_directory_link(outside, root / "link")
        (root / "folder.ewz").mkdir()
        shutil.copyfile(sample, root / "wrong.txt")
        shutil.copyfile(sample, root / "example.ewz")
        (root / "broken.ewz").write_bytes(b"invalid")
        before = snapshot(root)
        args = ["--root", str(root), "--exewiz", ewiz, "--taskwiz", twz]
        for enabled in (False, True):
            flags = ["--allow-process-list"] if enabled else []
            async with Client(StdioServerParameters(command=server, args=args + flags)) as client:
                tools = await tool_names(client)
                status = await call(client, "wiz_status", {})
                check_operations(status, tools)
                assert len(status["projects"]) == 20
                assert status["allow_process_list"] is enabled
                assert ("taskwiz_list" in tools) is enabled
                assert all(status["projects"][k]["available"] for k in ("exewiz", "taskwiz"))
                info = await call(client, "exewiz_inspect", {"path": "example.ewz"})
                assert info["id"] == "org.exewiz.orbit" and info["targets"] == ["web"]
                assert "update" not in info
                for path in ("example.ewz", "nested space 雪/other.EWIZ"):
                    result = await call(client, "exewiz_test", {"path": path})
                    assert result["ok"] is True and result["executed"] is False
                    assert result["report"]["info"] == info
                    (row,) = result["report"]["results"]
                    assert row["entry"] == "index.html" and row["target"] == "web"
                    assert row["files"] == 1 and row["bytes"] > 0
                for tool in ("exewiz_inspect", "exewiz_test"):
                    for path in ("../outside/secret.ewz", "link/secret.ewz", "broken.ewz",
                                 ".", "folder.ewz", "wrong.txt"):
                        await rejected(client, tool, {"path": path})
                    await rejected(client, tool, {"path": "example.ewz", "run": True})
                assert snapshot(root) == before
                if enabled:
                    processes = await call(client, "taskwiz_list", {"demo": True, "limit": 1})
                    assert len(processes["tasks"]) == 1
                    assert set(processes["tasks"][0]) == {"name", "cpu", "memory", "read_per_sec", "write_per_sec"}
                    for invalid in ({"limit": 0}, {"limit": 51}, {"end": 42}):
                        await rejected(client, "taskwiz_list", invalid)
                else:
                    await rejected(client, "taskwiz_list", {"demo": True}, hidden=True)
        print("PASS 20 guides, package verification, workspace boundaries and opt-in process snapshots")


if __name__ == "__main__":
    asyncio.run(check(*sys.argv[1:]))
