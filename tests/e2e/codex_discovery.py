"""Check the registered read-only McpWiz catalog without starting a chat."""

import asyncio
import json

from stdio_release_smoke import READ_TOOLS


def verify_catalog(data):
    servers = [entry for entry in data if entry["name"] == "mcpwiz"]
    if len(servers) != 1:
        raise ValueError("Expected one registered server named mcpwiz")
    server = servers[0]
    if server.get("toolsError"):
        raise ValueError("Codex could not list McpWiz tools")
    tools = server["tools"]
    if tools.keys() != READ_TOOLS:
        missing = sorted(READ_TOOLS - tools.keys())
        extra = sorted(tools.keys() - READ_TOOLS)
        raise ValueError(f"Unexpected catalog. Missing {missing}, extra {extra}")
    for name, tool in tools.items():
        if tool["name"] != name or tool["inputSchema"]["type"] != "object":
            raise ValueError(f"Invalid tool description for {name}")


async def discover():
    server = await asyncio.create_subprocess_exec(
        "codex", "app-server", "--listen", "stdio://",
        stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE,
        stderr=asyncio.subprocess.DEVNULL, limit=8 * 1024 * 1024,
    )

    async def exchange(request_id, method, params):
        request = {"jsonrpc": "2.0", "method": method, "params": params}
        if request_id is not None:
            request["id"] = request_id
        server.stdin.write(json.dumps(request).encode() + b"\n")
        await server.stdin.drain()
        if request_id is None:
            return
        while line := await server.stdout.readline():
            reply = json.loads(line)
            if reply.get("id") != request_id or "method" in reply:
                continue
            if "error" in reply:
                raise RuntimeError(f"Codex rejected {method}, code {reply['error']['code']}")
            return reply["result"]
        raise RuntimeError(f"Codex closed the connection during {method}")

    try:
        async with asyncio.timeout(60):
            await exchange(1, "initialize", {
                "clientInfo": {"name": "mcpwiz_discovery", "version": "1.0"},
                "capabilities": {"experimentalApi": True},
            })
            await exchange(None, "initialized", {})
            result = await exchange(2, "mcpServerStatus/list", {
                "serverName": "mcpwiz", "detail": "toolsAndAuthOnly",
            })
            verify_catalog(result["data"])
            print(f"PASS Codex discovered all {len(READ_TOOLS)} read-only tools")
    finally:
        server.stdin.close()
        try:
            await asyncio.wait_for(server.wait(), 5)
        except TimeoutError:
            server.kill()
            await server.wait()


if __name__ == "__main__":
    asyncio.run(discover())
