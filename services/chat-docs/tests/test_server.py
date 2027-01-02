"""The real server, called by the client of the `mcp` library."""

import base64
import os
import socket
import subprocess
import sys
import time
import unittest
from pathlib import Path

import httpx2
from mcp.client.client import Client
from mcp.client.streamable_http import streamable_http_client

ROOT = Path(__file__).parents[1]
KEY = {"Authorization": "Bearer secret"}


def start(**settings: str) -> subprocess.Popen:
    return subprocess.Popen(
        [sys.executable, "-m", "chat_docs"],
        cwd=ROOT,
        env={**os.environ, **settings},
        stderr=subprocess.PIPE,
        text=True,
    )


class ServerTest(unittest.IsolatedAsyncioTestCase):
    @classmethod
    def setUpClass(cls):
        with socket.create_server(("127.0.0.1", 0)) as free:
            port = free.getsockname()[1]
        cls.url = f"http://127.0.0.1:{port}"
        cls.server = start(CHAT_DOCS_KEY="secret", CHAT_DOCS_LISTEN=f"127.0.0.1:{port}")
        cls.addClassCleanup(cls.server.communicate)
        cls.addClassCleanup(cls.server.kill)
        for _ in range(200):
            try:
                if httpx2.get(f"{cls.url}/healthz").text == "ok":
                    return
            except httpx2.ConnectError:
                time.sleep(0.05)
        raise TimeoutError("the server does not start")

    async def test_lists_and_calls(self):
        async with httpx2.AsyncClient(headers=KEY) as http:
            transport = streamable_http_client(f"{self.url}/mcp", http_client=http)
            async with Client(transport) as client:
                listed = await client.list_tools()
                names = [tool.name for tool in listed.tools]
                self.assertEqual(
                    names,
                    [
                        *("create_xlsx", "create_docx", "create_pptx"),
                        *("edit_xlsx", "edit_docx", "edit_pptx"),
                        *("read_xlsx", "read_docx", "read_pptx"),
                        "read_attachment",
                    ],
                )

                arguments = {"title": "Čaj 1", "blocks": [{"type": "paragraph", "text": "a"}]}
                result = await client.call_tool("create_docx", arguments)
                self.assertFalse(result.is_error)
                outline, file = result.content
                self.assertTrue(outline.text.startswith("Made Čaj 1.docx:"))
                self.assertEqual(file.resource.uri, "file:///%C4%8Caj%201.docx")
                self.assertTrue(base64.b64decode(file.resource.blob).startswith(b"PK"))

                result = await client.call_tool("create_docx", {"title": "a"})
                self.assertTrue(result.is_error)
                self.assertIn("blocks: Field required", result.content[0].text)

                result = await client.call_tool("create_pdf", {})
                self.assertTrue(result.is_error)

                sample = (ROOT / "samples/sample.docx").read_bytes()
                content = base64.b64encode(sample).decode()
                result = await client.call_tool("read_attachment", {"content": content})
                text = base64.b64decode(result.content[0].resource.blob).decode()
                self.assertTrue(text.startswith("# Správa o projekte"))
                file = {"name": "Správa.docx", "content": content}
                change = {"type": "replace_text", "replace": "Plán", "everywhere": False}
                edits = [{**change, "find": "Správa o projekte"}]
                result = await client.call_tool("edit_docx", {"file": file, "edits": edits})
                self.assertFalse(result.is_error, result.content[0].text)
                self.assertTrue(result.content[0].text.startswith("Changed Správa.docx:\n- 'Spr"))
                self.assertEqual(result.content[1].resource.uri, "file:///Spr%C3%A1va.docx")
                result = await client.call_tool("read_docx", {"file": file})
                self.assertFalse(result.is_error, result.content[0].text)
                self.assertIn("\n[Title] Správa o projekte\n", result.content[0].text)
                result = await client.call_tool("read_xlsx", {"file": file})
                self.assertTrue(result.is_error)
                self.assertIn("use the tool read_docx", result.content[0].text)
                edits = [{**change, "find": "nowhere"}]
                result = await client.call_tool("edit_docx", {"file": file, "edits": edits})
                self.assertTrue(result.is_error)
                self.assertIn("Edit 1 (replace_text): 'nowhere' is not", result.content[0].text)

                for content, reason in [("UEsD", "It is damaged."), ("?", "not base64")]:
                    result = await client.call_tool("read_attachment", {"content": content})
                    self.assertTrue(result.is_error)
                    self.assertIn(reason, result.content[0].text)

    def test_needs_the_key(self):
        for headers in [{}, {"Authorization": "Bearer wrong"}, {"Authorization": "secret"}]:
            response = httpx2.post(f"{self.url}/mcp", headers=headers, json={})
            self.assertEqual(response.status_code, 401)

    def test_refuses_large_requests(self):
        headers = {**KEY, "Accept": "application/json", "Content-Type": "application/json"}
        response = httpx2.post(f"{self.url}/mcp", headers=headers, content=b" " * (31 << 20))
        self.assertEqual(response.status_code, 413)


class SettingsTest(unittest.TestCase):
    def test_says_what_is_wrong(self):
        for settings, reason in [
            ({"CHAT_DOCS_KEY": ""}, "CHAT_DOCS_KEY is not set"),
            ({"CHAT_DOCS_KEY": "a", "CHAT_DOCS_LISTEN": "8090"}, "CHAT_DOCS_LISTEN must be"),
            ({"CHAT_DOCS_KEY": "a", "CHAT_DOCS_TEMPLATES": "/none"}, "/none is not a folder"),
        ]:
            with self.subTest(reason), start(**settings) as server:
                self.assertIn(reason, server.communicate(timeout=20)[1])
                self.assertEqual(server.returncode, 1)


if __name__ == "__main__":
    unittest.main()
