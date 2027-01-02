"""The MCP server. See docs/documents.md."""

import base64
import binascii
import hmac
import logging
from functools import partial
from urllib.parse import quote

import anyio
import mcp_types as types
from mcp.server.lowlevel import Server
from mcp.server.transport_security import TransportSecuritySettings
from starlette.applications import Starlette
from starlette.responses import PlainTextResponse
from starlette.routing import Route

from . import details, edit, read, tools
from .tools import Refused, Tool

# For a file of 20 MB in base64, which llama-chat takes from users. Models write far less.
MAX_REQUEST = 30 << 20
# llama-chat calls it when a user attaches a file, and does not show it to models.
READ = types.Tool(
    name="read_attachment",
    description="Returns the text of a PDF, .docx, .xlsx or .pptx file.",
    input_schema={
        "type": "object",
        "required": ["content"],
        "properties": {"content": {"type": "string", "description": "The file in base64"}},
    },
    annotations=types.ToolAnnotations(read_only_hint=True, open_world_hint=False),
)

log = logging.getLogger("chat_docs")


def app(all_tools: list[Tool], key: str):
    """The ASGI app. Only `/healthz` works without the key."""
    runs = {tool.name: partial(tools.run, tool) for tool in all_tools}
    runs |= {editor.name: partial(edit.run, editor) for editor in edit.EDITORS}
    runs |= {reader.name: partial(details.run, reader) for reader in details.READERS}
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
                for tool in [*all_tools, *edit.EDITORS, *details.READERS]
            ]
            + [READ]
        )

    async def call_tool(_, params: types.CallToolRequestParams) -> types.CallToolResult:
        if params.name == READ.name:
            return await read_attachment(params.arguments or {})
        run = runs.get(params.name)
        if run is None:
            return failure(f"There is no tool {params.name!r}.")
        try:
            file = await anyio.to_thread.run_sync(run, params.arguments or {}, limiter=one)
        except Refused as refused:
            return failure(str(refused))
        except Exception:
            log.exception("%s failed", params.name)
            return failure("It did not work because of an error in the server.")
        if isinstance(file, str):
            log.info("%s: %d characters", params.name, len(file))
            return types.CallToolResult(content=[types.TextContent(type="text", text=file)])
        log.info("%s: %d bytes", params.name, len(file.content))
        return types.CallToolResult(
            content=[
                types.TextContent(type="text", text=file.outline),
                blob(file.name, file.mime, file.content),
            ]
        )

    async def read_attachment(arguments: dict) -> types.CallToolResult:
        try:
            content = base64.b64decode(arguments.get("content", ""), validate=True)
        except (TypeError, ValueError, binascii.Error):
            return failure("content is not base64")
        try:
            text = await anyio.to_thread.run_sync(read.read, content, limiter=one)
        except read.Unreadable as reason:
            log.info("read_attachment: %d bytes refused: %s", len(content), reason)
            return failure(str(reason))
        log.info("read_attachment: %d bytes", len(content))
        # Not as text, which clients may cut.
        return types.CallToolResult(content=[blob("text.txt", "text/plain", text.encode())])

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


def blob(name: str, mime: str, content: bytes) -> types.EmbeddedResource:
    data = base64.b64encode(content).decode()
    uri = f"file:///{quote(name)}"
    return types.EmbeddedResource(
        resource=types.BlobResourceContents(uri=uri, mime_type=mime, blob=data)
    )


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
