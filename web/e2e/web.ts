/** A stand-in for SearXNG, for Exa and for a site on the web. */
import { createServer } from "node:http";

const SITE = "http://127.0.0.1:18092";

const results = [
  {
    title: "Garden hoses and how to choose the right one for your garden",
    url: `${SITE}/hoses`,
    content: "Hoses are 20 m long.",
    publishedDate: "2026-12-30T00:00:00",
  },
  { title: "Trap", url: "javascript:document.title='hacked'", content: "" },
  { title: "Tea <b>", url: "https://tea.example/", content: "About tea" },
];

/** What Exa answers to a browser. */
const answer = {
  results: [
    {
      title: "Found by the browser",
      url: `${SITE}/hoses`,
      highlights: ["Hoses"],
    },
  ],
};

createServer(async (request, response) => {
  let body = "";
  for await (const part of request) {
    body += String(part);
  }
  if (request.url === "/healthz") {
    response.end("ok");
  } else if (request.url?.startsWith("/mcp")) {
    // The page comes from another address, so the browser asks first whether it may.
    response.setHeader("access-control-allow-origin", "*");
    response.setHeader("access-control-allow-headers", "content-type");
    if (request.method === "OPTIONS") {
      response.writeHead(204).end();
      return;
    }
    if (!body.includes("browser") || request.headers.cookie) {
      response.writeHead(429).end();
      return;
    }
    const text = JSON.stringify(answer);
    const message = { result: { content: [{ type: "text", text }] } };
    response.end(`event: message\ndata: ${JSON.stringify(message)}\n\n`);
  } else if (request.url === "/search" && body.includes("nowhere")) {
    response.writeHead(500).end();
  } else if (request.url === "/search") {
    response.writeHead(200, { "content-type": "application/json" });
    response.end(JSON.stringify({ results, unresponsive_engines: [] }));
  } else if (request.url === "/hoses") {
    response.writeHead(200, { "content-type": "text/html; charset=utf-8" });
    response.end(
      "<title>All hoses</title><p>The best hose is <b>green</b>.</p>",
    );
  } else {
    response.writeHead(404).end();
  }
}).listen(18092, "127.0.0.1");
