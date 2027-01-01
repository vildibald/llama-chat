import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { defineConfig, devices } from "@playwright/test";

// The tests run in processes of their own, which read this file again and inherit the variable.
process.env["E2E_DB"] ??= join(
  mkdtempSync(join(tmpdir(), "llama-chat-e2e-")),
  "test.sqlite",
);

/** What admins change is there for all users, so nothing else may run at the same time. */
const FOR_ALL = ["announcements.spec.ts", "preferred.spec.ts"];

export default defineConfig({
  testDir: "e2e",
  // Each test has its own user, so they do not disturb each other.
  fullyParallel: true,
  forbidOnly: !!process.env["CI"],
  timeout: 20_000,
  reporter: "list",
  use: {
    ...devices["Desktop Chrome"],
    // Session cookies need HTTPS, except on localhost.
    baseURL: "http://localhost:18070",
    permissions: ["clipboard-read", "clipboard-write"],
  },
  projects: [
    { name: "chat", testIgnore: FOR_ALL },
    {
      name: "for-all",
      testMatch: FOR_ALL,
      dependencies: ["chat"],
    },
  ],
  webServer: [
    { command: "node e2e/llama-lb.ts", url: "http://127.0.0.1:18080/healthz" },
    { command: "node e2e/mcp.ts", url: "http://127.0.0.1:18090/healthz" },
    { command: "node e2e/web.ts", url: "http://127.0.0.1:18092/healthz" },
    {
      command:
        "../target/debug/chat-bff --config e2e/config.yaml serve > /dev/null",
      url: "http://127.0.0.1:18070/healthz",
    },
  ],
});
