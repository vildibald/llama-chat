import assert from "node:assert/strict";
import { test } from "node:test";

import type { AnswerEvent } from "../src/events.ts";
import {
  addEvent,
  answerText,
  cancelTools,
  isAsking,
  browsed,
  noted,
  pictureWork,
  readArguments,
  toEntries,
  toolWork,
  type Item,
  type Part,
} from "../src/items.ts";

const says = (role: string, text: string): Item => ({
  type: "message",
  role,
  content: [{ type: "text", text }],
});

const call = (id: string, name: string): Item => ({
  type: "function_call",
  call_id: id,
  name,
  arguments: "{}",
});

const result = (id: string, output: string): Item => ({
  type: "function_call_output",
  call_id: id,
  output,
});

const file = { id: "f", name: "a.png", mime: "image/png", size: 3 };

const events: AnswerEvent[] = [
  { name: "reasoning", data: { delta: "H" } },
  { name: "reasoning", data: { delta: "m" } },
  { name: "tool_call", data: { id: "1", name: "add", arguments: "{}" } },
  {
    name: "tool_result",
    data: { id: "1", output: "3", files: [], is_error: false },
  },
  { name: "tool_call", data: { id: "1", name: "sub", arguments: "{}" } },
  {
    name: "tool_result",
    data: { id: "1", output: "4", files: [file], is_error: true },
  },
  { name: "text", data: { delta: "Thr" } },
  { name: "text", data: { delta: "ee" } },
];

test("stored items and live events look the same", () => {
  const live: Part[] = [];
  for (const event of events) {
    addEvent(live, event);
  }
  const reasoning = {
    type: "reasoning",
    summary: [],
    content: [{ type: "x", text: "Hm" }],
  };
  const items = [
    says("user", "Hi"),
    reasoning,
    call("1", "add"),
    result("1", "3"),
    call("1", "sub"),
    { ...result("1", "4"), llama_chat: { files: [file], is_error: true } },
    says("assistant", "Three"),
    says("user", "Thanks"),
  ];
  assert.deepEqual(toEntries(items), [
    { role: "user", text: "Hi", pictures: [], documents: [] },
    { role: "assistant", parts: live },
    { role: "user", text: "Thanks", pictures: [], documents: [] },
  ]);
  assert.equal(live.length, 4);
  assert.equal(answerText(live), "Three");
});

test("reasoning can be a summary, or sealed", () => {
  const summary = [{ type: "summary_text", text: "Short" }];
  const items = [{ type: "reasoning", summary }, { type: "reasoning" }];
  const parts = [{ kind: "reasoning", text: "Short" }];
  assert.deepEqual(toEntries(items), [{ role: "assistant", parts }]);
});

test("a stop cancels only tools that still run", () => {
  const parts: Part[] = [];
  for (const event of events.slice(0, 5)) {
    addEvent(parts, event);
  }
  cancelTools(parts);
  const tools = parts.filter((part) => part.kind === "tool");
  assert.deepEqual(
    tools.map((tool) => [tool.output, tool.failed]),
    [
      ["3", false],
      ["Cancelled.", true],
    ],
  );
});

test("pictures and videos of messages and answers", () => {
  const plan = { ...file, id: "p", name: "plan.pdf", chars: 9 };
  const items: Item[] = [
    { ...says("user", "Mix"), llama_chat: { files: [file, plan] } },
    { ...says("assistant", ""), llama_chat: { files: [file], videos: [] } },
    says("user", "Film"),
    call("1", "media__make_video"),
    {
      ...result("1", "ok"),
      llama_chat: { files: [], videos: ["v"], model: "m" },
    },
  ];
  const [asked, answer, , filmed] = toEntries(items);
  const pictures = [{ url: "/api/files/f", name: "a.png", file }];
  const documents = [plan];
  assert.deepEqual(asked, { role: "user", text: "Mix", pictures, documents });
  const live: Part[] = [];
  addEvent(live, { name: "media", data: { files: [file], videos: [] } });
  assert.deepEqual(answer, { role: "assistant", parts: live });
  assert.equal(answerText(live), "");
  const part = filmed?.role === "assistant" ? filmed.parts[0] : undefined;
  assert.deepEqual(part?.kind === "tool" && part.videos, ["v"]);
  assert.equal(part?.kind === "tool" && part.model, "m");
});

test("says what is done until a picture is there", () => {
  const wants = (kind: "image" | "video", files = [file]): string => {
    const llama_chat = { files, media: { kind } };
    return pictureWork(toEntries([{ ...says("user", "Fox"), llama_chat }])[0]);
  };
  assert.equal(wants("image", []), "The picture is being made…");
  assert.equal(wants("image"), "The picture is being edited…");
  assert.equal(wants("video"), "");
  const llama_chat = { files: [file] };
  const [seen] = toEntries([{ ...says("user", "Look"), llama_chat }]);
  assert.equal(pictureWork(seen), "");
  assert.equal(pictureWork(undefined), "");

  const calls = ["make_image", "edit_image", "make_video"];
  const parts: Part[] = [];
  for (const name of calls) {
    const data = { id: name, name: `media__${name}`, arguments: "{}" };
    addEvent(parts, { name: "tool_call", data });
  }
  assert.deepEqual(parts.map(toolWork), [
    "The picture is being made…",
    "The picture is being edited…",
    "",
  ]);
  cancelTools(parts);
  assert.deepEqual(parts.map(toolWork), ["", "", ""]);
});

test("a tool asks until it has an answer", () => {
  const question = { id: "q", computer: "pc", tool: "run" };
  const asking = (): Part[] => {
    const parts: Part[] = [];
    addEvent(parts, {
      name: "tool_call",
      data: { id: "1", name: "pc-app__run", arguments: "{}" },
    });
    assert.ok(!isAsking(parts));
    addEvent(parts, { name: "approval", data: { call: "1", ...question } });
    assert.ok(isAsking(parts));
    assert.deepEqual(parts[0]?.kind === "tool" && parts[0].question, question);
    return parts;
  };

  const allowed = asking();
  addEvent(allowed, { name: "approved", data: { call: "1" } });
  assert.ok(!isAsking(allowed));

  const denied = asking();
  addEvent(denied, {
    name: "tool_result",
    data: { id: "1", output: "No", files: [], is_error: true },
  });
  assert.ok(!isAsking(denied));

  const stopped = asking();
  cancelTools(stopped);
  assert.ok(!isAsking(stopped));
});

test("a person can read the arguments of a call", () => {
  assert.deepEqual(readArguments('{"code":"a\\nb","size":2,"at":[1]}'), [
    { name: "code", text: "a\nb" },
    { name: "size", text: "2" },
    { name: "at", text: "[\n  1\n]" },
  ]);
  assert.deepEqual(readArguments("{}"), []);
  // What is not right is shown as it is.
  for (const wrong of ["{", "[1]", "null"]) {
    assert.deepEqual(readArguments(wrong), [{ name: "", text: wrong }]);
  }
});

test("only a note that was saved is shown", () => {
  const save = (input: string, is_error = false): string => {
    const parts: Part[] = [];
    const data = { id: "1", name: "memory__save", arguments: input };
    addEvent(parts, { name: "tool_call", data });
    const [part] = parts;
    assert.ok(part?.kind === "tool");
    assert.equal(noted(part), "");
    const result = { id: "1", output: "", files: [], is_error };
    addEvent(parts, { name: "tool_result", data: result });
    return noted(part);
  };
  assert.equal(save('{"text":"Likes tea"}'), "Likes tea");
  assert.equal(save('{"text":"Likes tea"}', true), "");
  assert.equal(save("{", true), "");
  assert.equal(save("{}"), "");
});

test("a call on the web shows its pages, but only real addresses", () => {
  const call = (name: string, input: string, is_error = false) => {
    const sources = [
      "https://www.a.example/b",
      "javascript:alert(1)",
      "http://",
    ];
    const items: Item[] = [
      { type: "function_call", call_id: "1", name, arguments: input },
      {
        type: "function_call_output",
        call_id: "1",
        output: "",
        llama_chat: {
          is_error,
          sources: sources.map((url) => ({ title: "A", url })),
        },
      },
    ];
    const [entry] = toEntries(items);
    assert.ok(entry?.role === "assistant" && entry.parts[0]?.kind === "tool");
    return browsed(entry.parts[0]);
  };
  const page = {
    title: "A",
    url: "https://www.a.example/b",
    host: "a.example",
  };
  assert.deepEqual(call("web__search", '{"words":"tea"}'), {
    words: "tea",
    pages: [page],
  });
  assert.deepEqual(call("web__read", '{"url":"x"}'), {
    words: "",
    pages: [page],
  });
  assert.equal(call("web__read", "{", true), null);
  assert.equal(call("docs__read", "{}"), null);
});
