/** A stand-in for llama-lb. What a model answers depends on the message. */
import {
  createServer,
  type IncomingMessage,
  type ServerResponse,
} from "node:http";
import { setTimeout as sleep } from "node:timers/promises";

import { MARKDOWN } from "./answers.ts";

interface Question {
  model: string;
  messages: { role: string; content: string }[];
  tools?: { function: { name: string } }[];
}

/** By the name of the user. */
const ids = new Map<string, number>();
const keys = new Map<string, object[]>();
/** How often each user has asked the same. */
const asked = new Map<string, number>();

async function read(request: IncomingMessage): Promise<unknown> {
  let text = "";
  for await (const chunk of request) {
    text += String(chunk);
  }
  return text ? JSON.parse(text) : null;
}

function json(response: ServerResponse, body: unknown, status = 200): void {
  response.writeHead(status, { "content-type": "application/json" });
  response.end(JSON.stringify(body));
}

async function answer(
  response: ServerResponse,
  user: string,
  question: Question,
): Promise<void> {
  const text = question.messages.at(-1)?.content ?? "";
  const times = (asked.get(user + text) ?? 0) + 1;
  asked.set(user + text, times);
  if (text.startsWith("fail") && times === 1) {
    json(response, { error: { message: "the engine is out of memory" } }, 400);
    return;
  }
  response.writeHead(200, { "content-type": "text/event-stream" });
  const send = (choice: object): void => {
    response.write(`data: ${JSON.stringify({ choices: [choice] })}\n\n`);
  };
  send({ delta: { reasoning_content: "Let me see." } });
  // "use a b" calls these tools of the server docs.
  if (text.startsWith("use ")) {
    const names = text.split(" ").slice(1);
    names.forEach((name, index) => {
      const call = { name: `docs__${name}`, arguments: '{"a":1}' };
      const calls = [{ index, id: `call-${index}`, function: call }];
      send({ delta: { tool_calls: calls } });
    });
    send({ delta: {}, finish_reason: "tool_calls" });
    response.end("data: [DONE]\n\n");
    return;
  }
  let words: string[];
  if (text.startsWith("slow")) {
    words = Array.from({ length: 300 }, (_, i) => `word${i} \n\n`);
  } else if (text === "tools") {
    const names = question.tools?.map((tool) => tool.function.name);
    words = [`has ${names?.join(" ") ?? "nothing"}.`];
  } else if (text === "markdown") {
    words = MARKDOWN.split(/(?<= )/);
  } else {
    const seen = question.messages.length;
    words = [`${question.model} read ${seen}: `, text, `, time ${times}`];
  }
  for (const word of words) {
    if (response.destroyed) {
      return;
    }
    send({ delta: { content: word } });
    await sleep(text.startsWith("slow") ? 30 : 1);
  }
  const reason = text.startsWith("cut") ? "length" : "stop";
  send({ delta: {}, finish_reason: reason });
  response.end("data: [DONE]\n\n");
}

createServer((request, response) => {
  void (async () => {
    const body = await read(request);
    const path = request.url ?? "";
    const bearer = request.headers.authorization?.slice("Bearer ".length) ?? "";
    const user = bearer.replace(/^(llb-token|sk-llb)-/, "");
    if (path === "/healthz") {
      json(response, "ok");
    } else if (path === "/admin/api/login") {
      const { username, password } = body as Record<string, string>;
      if (password === "right") {
        json(response, { token: `llb-token-${username}` });
      } else {
        json(response, {}, 401);
      }
    } else if (path === "/admin/api/me") {
      ids.set(user, ids.get(user) ?? ids.size + 1);
      json(response, { id: ids.get(user), username: user });
    } else if (path === "/admin/api/my/keys" && request.method === "GET") {
      json(response, { items: keys.get(user) ?? [] });
    } else if (path === "/admin/api/my/keys") {
      const key = { id: `key-${user}`, enabled: true, expires_at: null };
      keys.set(user, [key]);
      json(response, { ...key, key: `sk-llb-${user}` }, 201);
    } else if (path === "/v1/models") {
      const model = (id: string, output: string): object => ({
        id,
        output_modalities: [output],
        api: ["openai"],
      });
      const data = [
        model("alpha", "text"),
        model("beta", "text"),
        model("painter", "image"),
      ];
      json(response, { data });
    } else if (path === "/v1/chat/completions") {
      await answer(response, user, body as Question);
    } else {
      json(response, {}, 404);
    }
  })();
}).listen(18080, "127.0.0.1");
