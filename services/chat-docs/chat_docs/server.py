"""The MCP server. See docs/documents.md."""

import base64
import hmac
import logging
from urllib.parse import quote

import anyio
import mcp_types as types
from mcp.server.lowlevel import Server
from mcp.server.transport_security import TransportSecuritySettings
from starlette.applications import Starlette
from starlette.responses import PlainTextResponse
from starlette.routing import Route

from . import tools
from .tools import Refused, Tool

# Far more than a model can write in one answer.
MAX_REQUEST = 4 << 20

log = logging.getLogger("chat_docs")


def app(all_tools: list[Tool], key: str):
    """The ASGI app. Only `/healthz` works without the key."""
    by_name = {tool.name: tool for tool in all_tools}
    # Rendering needs one core, and the libraries do not promise to work in several threads.
    one = anyio.CapacityLimiter(1)

    async def list_tools(_, __) -> types.ListToolsResult:
        return types.ListToolsResult(
            tools=[
                types.Tool(
                    name=tool.name,
                    description=f"{tool.description} Example: {tool.example()}",
                    input_schema=tool.schema(),
                    annotations=types.ToolAnnotations(read_only_hint=True, open_world_hint=False),
                )
                for tool in all_tools
            ]
        )

    async def call_tool(_, params: types.CallToolRequestParams) -> types.CallToolResult:
        tool = by_name.get(params.name)
        if tool is None:
            return failure(f"There is no tool {params.name!r}.")
        try:
            file = await anyio.to_thread.run_sync(
                tools.run, tool, params.arguments or {}, limiter=one
            )
        except Refused as refused:
            return failure(str(refused))
        except Exception:
            log.exception("%s failed", tool.name)
            return failure("The file could not be made because of an error in the server.")
        log.info("%s: %d bytes", tool.name, len(file.content))
        resource = types.BlobResourceContents(
            uri=f"file:///{quote(file.name)}",
            mime_type=file.mime,
            blob=base64.b64encode(file.content).decode(),
        )
        return types.CallToolResult(
            content=[
                types.TextContent(type="text", text=file.outline),
                types.EmbeddedResource(resource=resource),
            ]
        )

    async def healthz(_) -> PlainTextResponse:
        return PlainTextResponse("ok")

    server = Server("chat-docs", on_list_tools=list_tools, on_call_tool=call_tool)
    inner = server.streamable_http_app(
        json_response=True,
        stateless_http=True,
        max_request_body_size=MAX_REQUEST,
        # The check of the host is for servers without a key.
        transport_security=TransportSecuritySettings(enable_dns_rebinding_protection=False),
        custom_starlette_routes=[Route("/healthz", healthz)],
    )
    return KeyCheck(inner, key)


def failure(text: str) -> types.CallToolResult:
    return types.CallToolResult(content=[types.TextContent(type="text", text=text)], is_error=True)


class KeyCheck:
    def __init__(self, inner: Starlette, key: str) -> None:
        self.inner = inner
        self.expected = f"Bearer {key}".encode()

    async def __call__(self, scope, receive, send) -> None:
        if scope["type"] == "http" and scope["path"] != "/healthz":
            given = dict(scope["headers"]).get(b"authorization", b"")
            if not hmac.compare_digest(given, self.expected):
                await PlainTextResponse("wrong key", 401)(scope, receive, send)
                return
        await self.inner(scope, receive, send)
