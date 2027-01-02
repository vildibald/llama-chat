import assert from "node:assert/strict";
import { test } from "node:test";

import { isDesktop, readVariables, splitCommand } from "../src/desktop.ts";

test("a command line has parts as in a shell", () => {
  for (const [line, parts] of [
    ["uvx mcp-for-blender", ["uvx", "mcp-for-blender"]],
    ["  npx  -y\ta ", ["npx", "-y", "a"]],
    [`a 'b c' "d e"f`, ["a", "b c", "d ef"]],
    [`a "" '\\n'`, ["a", "", "\\n"]],
    [`/My\\ App/x "a\\"b" "c\\d"`, ["/My App/x", 'a"b', "c\\d"]],
    ["", []],
  ] as const) {
    assert.deepEqual(splitCommand(line), parts, line);
  }
  assert.equal(splitCommand("a 'b"), null);
});

test("variables are lines", () => {
  assert.deepEqual(readVariables("A=b=c\n\n B = d "), { A: "b=c", B: "d" });
  assert.deepEqual(readVariables(""), {});
  assert.equal(readVariables("A"), null);
  assert.equal(readVariables("=a"), null);
});

test("this is not the app", () => {
  assert.equal(isDesktop, false);
});
