"""Run against the official MCP SDK, ExeWiz 0.5.1 and TaskWiz 0.1.0 using synthetic inputs."""
import asyncio
import shutil
import sys
import tempfile
from pathlib import Path

from mcp import Client, StdioServerParameters
from stdio_release_smoke import call, rejected, tool_names


async def check(server, ewiz, twz, sample):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        shutil.copyfile(sample, root / "example.ewz")
        (root / "broken.ewz").write_bytes(b"invalid")
        args = ["--root", temp, "--exewiz", ewiz, "--taskwiz", twz]
        for enabled in (False, True):
            flags = ["--allow-process-list"] if enabled else []
            async with Client(StdioServerParameters(command=server, args=args + flags)) as client:
                tools = await tool_names(client)
                status = await call(client, "wiz_status", {})
                assert len(status["projects"]) == 20
                assert status["allow_process_list"] is enabled
                assert ("taskwiz_list" in tools) is enabled
                assert all(status["projects"][k]["available"] for k in ("exewiz", "taskwiz"))
                info = await call(client, "exewiz_inspect", {"path": "example.ewz"})
                assert info["id"] == "org.exewiz.orbit" and info["targets"] == ["web"]
                assert "update" not in info
                for path in ("../outside.ewz", "broken.ewz", "."):
                    await rejected(client, "exewiz_inspect", {"path": path})
                if enabled:
                    snapshot = await call(client, "taskwiz_list", {"demo": True, "limit": 1})
                    assert len(snapshot["tasks"]) == 1
                    assert set(snapshot["tasks"][0]) == {"name", "cpu", "memory", "read_per_sec", "write_per_sec"}
                    for invalid in ({"limit": 0}, {"limit": 51}, {"end": 42}):
                        await rejected(client, "taskwiz_list", invalid)
                else:
                    await rejected(client, "taskwiz_list", {"demo": True}, hidden=True)
        print("PASS 20 guides, package verification, workspace boundaries and opt-in process snapshots")


if __name__ == "__main__":
    asyncio.run(check(*sys.argv[1:]))
