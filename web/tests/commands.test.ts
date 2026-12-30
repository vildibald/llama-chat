import assert from "node:assert/strict";
import { test } from "node:test";

import { commandsFor, matching, split } from "../src/commands.ts";

const skill = (name: string, usable = true) => ({
  name,
  description: `About ${name}`,
  usable,
});
const skills = [skill("xlsx"), skill("video-notes"), skill("docx", false)];
const all = commandsFor(["chat", "video"], skills);
const names = (commands: { name: string }[]): string[] =>
  commands.map(({ name }) => name);

test("offers only what the user can use", () => {
  assert.deepEqual(names(all), ["video", "xlsx", "video-notes"]);
  assert.deepEqual(names(commandsFor(["chat"], skills)), [
    "xlsx",
    "video-notes",
  ]);
  // Skills are for chat models.
  assert.deepEqual(names(commandsFor(["video"], skills)), ["video"]);
});

test("a skill does not take the name of a mode", () => {
  const commands = commandsFor(["chat", "video"], [skill("video")]);
  assert.deepEqual(names(commands), ["video"]);
  assert.equal(commands[0]?.skill, undefined);
  assert.deepEqual(commandsFor(["chat"], [skill("video")]), []);
});

test("finds commands by their beginning", () => {
  assert.equal(matching(all, "/").length, 3);
  assert.deepEqual(names(matching(all, "/Vid")), ["video", "video-notes"]);
  for (const text of ["", "video", " /video", "/video ", "/etc/hosts", "//"]) {
    assert.deepEqual(matching(all, text), [], text);
  }
});

test("takes the command from a text", () => {
  for (const [text, name, rest] of [
    ["/video a red fox", "video", "a red fox"],
    ["/Video  a\nred fox ", "video", "a\nred fox "],
    ["/xlsx\nmy costs", "xlsx", "my costs"],
    ["/video ", "video", ""],
  ] as const) {
    const found = split(all, text);
    assert.equal(found?.command.name, name);
    assert.equal(found.rest, rest);
  }
  for (const text of [
    "/video",
    "/image a red fox",
    "/docx a letter",
    "/etc/hosts is a file",
    "make /video a",
    " /video a",
    "/ video",
  ]) {
    assert.equal(split(all, text), null, text);
  }
});
