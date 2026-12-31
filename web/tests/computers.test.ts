import assert from "node:assert/strict";
import { test } from "node:test";

import { guessSystem, stepsFor } from "../src/computers.ts";

test("the system comes from the browser", () => {
  for (const [agent, system] of [
    ["Mozilla/5.0 (Windows NT 10.0; Win64; x64)", "windows"],
    ["Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", "macos"],
    ["Mozilla/5.0 (X11; Linux x86_64)", "linux"],
    ["Mozilla/5.0 (X11; Linux aarch64)", "linux-arm"],
    ["something else", "linux"],
  ] as const) {
    assert.equal(guessSystem(agent), system, agent);
  }
});

test("the commands fit to the download", () => {
  const linux = stepsFor("linux", "https://chat.example.com", "CODE");
  const file = "llama-chat-connect-linux-x86_64";
  assert.ok(linux.link.endsWith(`/${file}`));
  assert.equal(
    linux.pair,
    `chmod +x ${file}\n./${file} pair https://chat.example.com CODE`,
  );
  const windows = stepsFor("windows", "https://chat.example.com", "CODE");
  assert.equal(windows.run, ".\\llama-chat-connect-windows-x86_64.exe run");
  assert.ok(!windows.pair.includes("chmod"));
});
