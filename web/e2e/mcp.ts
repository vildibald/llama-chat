/** A stand-in for an MCP server without sessions. */
import { createServer } from "node:http";

/** An orange square. */
const PICTURE =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8v4ThPwAG+gKo0m9ZxQAAAABJRU5ErkJggg==";

const tools = [
  { name: "draw", description: "Draws a picture", inputSchema: {} },
  { name: "report", description: "Writes a report", inputSchema: {} },
  { name: "memo", description: "Writes a memo", inputSchema: {} },
  { name: "fail", description: "Never works", inputSchema: {} },
].map((tool) => ({ ...tool, inputSchema: { type: "object" } }));

const text = (value: string): object => ({ type: "text", text: value });

const results: Record<string, object> = {
  draw: {
    content: [
      text("Drawn."),
      { type: "image", data: PICTURE, mimeType: "image/png" },
    ],
  },
  report: {
    content: [
      {
        type: "resource",
        resource: {
          uri: "file:///My%20report.html",
          mimeType: "text/html",
          blob: btoa("<script>document.title = 'hacked'</script>".repeat(30)),
        },
      },
    ],
  },
  memo: {
    content: [
      {
        type: "resource",
        resource: {
          uri: "file:///Tea.txt",
          mimeType: "text/plain",
          blob: btoa("Tea is out."),
        },
      },
    ],
  },
  fail: { content: [text("no paper")], isError: true },
};

function answer(method: string, params: Record<string, string>): object {
  if (method === "initialize") {
    const result = {
      protocolVersion: "2025-06-18",
      capabilities: { tools: {} },
      serverInfo: { name: "test", version: "1" },
    };
    return { result };
  }
  if (method === "tools/list") {
    return { result: { tools } };
  }
  const result = results[params["name"] ?? ""];
  return method === "tools/call" && result
    ? { result }
    : { error: { code: -32601, message: "not found" } };
}

createServer((request, response) => {
  if (request.url === "/healthz") {
    response.end("ok");
    return;
  }
  if (request.method !== "POST") {
    response.writeHead(405).end();
    return;
  }
  let body = "";
  request.on("data", (chunk) => (body += String(chunk)));
  request.on("end", () => {
    const { id, method, params } = JSON.parse(body) as {
      id?: number;
      method: string;
      params?: Record<string, string>;
    };
    if (id === undefined) {
      response.writeHead(202).end();
      return;
    }
    response.writeHead(200, { "content-type": "application/json" });
    const message = { jsonrpc: "2.0", id, ...answer(method, params ?? {}) };
    response.end(JSON.stringify(message));
  });
}).listen(18090, "127.0.0.1");
