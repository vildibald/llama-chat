import assert from "node:assert/strict";
import { test } from "node:test";

import { commandsFor, matching, split } from "../src/commands.ts";

const skill = (name: string, usable = true) => ({
  name,
  description: `About ${name}`,
  usable,
});
const skills = [skill("xlsx"), skill("video-notes"), skill("docx", false)];
const all = commandsFor(["chat", "image", "video"], skills);
const names = (commands: { name: string }[]): string[] =>
  commands.map(({ name }) => name);

test("offers only what the user can use", () => {
  assert.deepEqual(names(all), ["image", "video", "xlsx", "video-notes"]);
  assert.deepEqual(names(commandsFor(["chat"], skills)), [
    "xlsx",
    "video-notes",
  ]);
  // Skills are for chat models.
  assert.deepEqual(names(commandsFor(["image"], skills)), ["image"]);
});

test("a skill does not take the name of a mode", () => {
  const commands = commandsFor(["chat", "image"], [skill("image")]);
  assert.deepEqual(names(commands), ["image"]);
  assert.equal(commands[0]?.skill, undefined);
  assert.deepEqual(commandsFor(["chat"], [skill("image")]), []);
});

test("finds commands by their beginning", () => {
  assert.equal(matching(all, "/").length, 4);
  assert.deepEqual(names(matching(all, "/Vid")), ["video", "video-notes"]);
  for (const text of ["", "image", " /image", "/image ", "/etc/hosts", "//"]) {
    assert.deepEqual(matching(all, text), [], text);
  }
});

test("takes the command from a text", () => {
  for (const [text, name, rest] of [
    ["/image a red fox", "image", "a red fox"],
    ["/Image  a\nred fox ", "image", "a\nred fox "],
    ["/xlsx\nmy costs", "xlsx", "my costs"],
    ["/video ", "video", ""],
  ] as const) {
    const found = split(all, text);
    assert.equal(found?.command.name, name);
    assert.equal(found.rest, rest);
  }
  for (const text of [
    "/image",
    "/docx a letter",
    "/etc/hosts is a file",
    "make /image a",
    " /image a",
    "/ image",
  ]) {
    assert.equal(split(all, text), null, text);
  }
});
