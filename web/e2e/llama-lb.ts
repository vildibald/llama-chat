/** A stand-in for llama-lb. What a model answers depends on the message. */
import {
  createServer,
  type IncomingMessage,
  type ServerResponse,
} from "node:http";
import { setTimeout as sleep } from "node:timers/promises";

import { GREEN, MARKDOWN, PNG, WEBM } from "./answers.ts";

interface Part {
  type: string;
  text?: string;
}

interface Question {
  model: string;
  reasoning_effort?: string;
  messages: { role: string; content: string | Part[] }[];
  tools?: { function: { name: string } }[];
}

/** By the name of the user. */
const ids = new Map<string, number>();
const keys = new Map<string, object[]>();
/** How often each user has asked the same. */
const asked = new Map<string, number>();

/** The videos by their id: the user and when it began. */
const videos = new Map<string, { prompt: string; begun: number }>();

async function read(request: IncomingMessage): Promise<unknown> {
  const chunks: Buffer[] = [];
  for await (const chunk of request) {
    chunks.push(chunk as Buffer);
  }
  const body = Buffer.concat(chunks);
  const type = request.headers["content-type"] ?? "";
  if (type.startsWith("multipart/")) {
    const headers = { "content-type": type };
    return new Response(body, { headers }).formData();
  }
  return body.length > 0 ? JSON.parse(body.toString()) : null;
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
  const content = question.messages.at(-1)?.content ?? "";
  const parts =
    typeof content === "string" ? [{ type: "text", text: content }] : content;
  const text = parts.map((part) => part.text ?? "").join("");
  // For names. Without one, everything keeps the name that it has.
  if (JSON.stringify(question.messages[0]).includes("Always safe for work")) {
    const name = parts.some((part) => part.type === "image_url")
      ? `Seen by ${question.model}`
      : text.includes("fox")
        ? '"Clever foxes."'
        : "";
    response.writeHead(200, { "content-type": "text/event-stream" });
    const choice = { delta: { content: name }, finish_reason: "stop" };
    response.end(`data: ${JSON.stringify({ choices: [choice] })}\n\n`);
    return;
  }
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
  const call = (name: string, input: object): void => {
    const made = { name, arguments: JSON.stringify(input) };
    const calls = [{ index: 0, id: "call-0", function: made }];
    send({ delta: { tool_calls: calls } });
    send({ delta: {}, finish_reason: "tool_calls" });
    response.end("data: [DONE]\n\n");
  };
  // "memo" loads the skill for it, and then uses its tool.
  if (
    question.messages.some(
      ({ role, content }) => role === "user" && content === "memo",
    )
  ) {
    const last = question.messages.at(-1);
    if (last?.role === "user") {
      call("skills__load", { name: "memo" });
      return;
    }
    if (text.includes("Memos are short.")) {
      call("docs__memo", {});
      return;
    }
  }
  // "call a__b" calls the tool with this name.
  if (text.startsWith("call ")) {
    call(text.slice("call ".length), {
      code: `import bpy${"\n# more".repeat(40)}\nbpy.end()`,
    });
    return;
  }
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
  if (text === "draw" || text === "draw slow") {
    const prompt = text === "draw" ? "A cat" : "slow";
    call("media__make_image", { prompt, format: "square" });
    return;
  }
  // "note a" saves a note, and "find a b" looks for these words in earlier conversations.
  if (text.startsWith("note ")) {
    call("memory__save", { text: text.slice("note ".length) });
    return;
  }
  if (text.startsWith("find ")) {
    call("memory__search", { words: text.slice("find ".length) });
    return;
  }
  // "search a b" looks for these words on the web, and "read a" reads the page at this address.
  if (text.startsWith("search ")) {
    call("web__search", { words: text.slice("search ".length) });
    return;
  }
  if (text.startsWith("read ")) {
    call("web__read", { url: text.slice("read ".length) });
    return;
  }
  // "film waves" makes a video of waves.
  if (text.startsWith("film ")) {
    const prompt = text.slice("film ".length);
    call("media__make_video", { prompt, pictures: [], seconds: 5 });
    return;
  }
  // "change a" and "change slow" work on the first picture, "change usual" without naming a model.
  if (text.startsWith("change ")) {
    const prompt = text.startsWith("change slow") ? "slow" : "A dog";
    const model = text.startsWith("change usual") ? undefined : "painter";
    call("media__edit_image", { model, pictures: [1], prompt });
    return;
  }
  let words: string[];
  if (text.startsWith("slow")) {
    words = Array.from({ length: 300 }, (_, i) => `word${i} \n\n`);
  } else if (text === "tools") {
    const names = question.tools?.map((tool) => tool.function.name);
    const first = question.messages[0];
    const guide =
      first?.role === "system" ? ` Told: ${JSON.stringify(first.content)}` : "";
    words = [`has ${names?.join(" ") ?? "nothing"}.${guide}`];
  } else if (text === "effort") {
    words = [`effort ${question.reasoning_effort ?? "unset"}`];
  } else if (text.startsWith("look")) {
    const seen = parts.filter((part) => part.type === "image_url").length;
    words = [`sees ${seen}: ${text}`];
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
      const role = user.startsWith("admin-") ? "admin" : "standard";
      json(response, { id: ids.get(user), username: user, role });
    } else if (path === "/admin/api/my/keys" && request.method === "GET") {
      json(response, { items: keys.get(user) ?? [] });
    } else if (path === "/admin/api/my/keys") {
      const key = { id: `key-${user}`, enabled: true, expires_at: null };
      keys.set(user, [key]);
      json(response, { ...key, key: `sk-llb-${user}` }, 201);
    } else if (path === "/v1/models") {
      const model = (id: string, output: string, can?: string[]): object => ({
        id,
        input_modalities: id === "beta" ? ["text"] : ["text", "image"],
        output_modalities: [output],
        api: ["openai"],
        ...(id === "beta" && {
          reasoning_efforts: ["none", "low", "high"],
          default_reasoning_effort: "high",
        }),
        ...(can && {
          capabilities: Object.fromEntries(can.map((name) => [name, true])),
        }),
      });
      const data = [
        model("alpha", "text"),
        model("beta", "text"),
        model("painter", "image", ["image_generation", "image_edit"]),
        model("upscaler", "image", ["image_edit"]),
        model("filmer", "video", ["video_generation"]),
        model("masker", "image", ["image_edit", "mask"]),
      ];
      json(response, { data });
    } else if (path.startsWith("/v1/images/")) {
      const isForm = body instanceof FormData;
      const order = isForm
        ? (Object.fromEntries(body) as Record<string, unknown>)
        : (body as Record<string, unknown>);
      if (order["prompt"] === "slow") {
        return;
      }
      if (order["prompt"] === "fail") {
        json(response, { error: { message: "out of memory" } }, 400);
        return;
      }
      const content = "mask" in order ? GREEN : PNG;
      const picture = { b64_json: content.toString("base64") };
      const count = Number(order["n"] ?? 1);
      json(response, { data: Array.from({ length: count }, () => picture) });
    } else if (path === "/v1/videos") {
      const id = `video-${videos.size}`;
      const prompt = String((body as Record<string, unknown>)["prompt"]);
      videos.set(id, { prompt, begun: Date.now() });
      json(response, { id, status: "queued" });
    } else if (path.endsWith("/content")) {
      response.writeHead(200, { "content-type": "video/webm" });
      response.end(WEBM);
    } else if (path.startsWith("/v1/videos/")) {
      const video = videos.get(path.slice("/v1/videos/".length));
      // The server asks every two seconds.
      const isDone =
        video?.prompt !== "endless" && Date.now() - (video?.begun ?? 0) > 3000;
      const status = isDone ? "completed" : "in_progress";
      json(response, { status, progress: 40 });
    } else if (path === "/v1/chat/completions") {
      await answer(response, user, body as Question);
    } else {
      json(response, {}, 404);
    }
  })();
}).listen(18080, "127.0.0.1");
