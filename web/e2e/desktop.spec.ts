import type { Page } from "@playwright/test";

import type { LocalState, NewServer } from "../src/desktop";
import { expect, test as base } from "./setup";

/** What the page has asked the app for. */
type Calls = [string, unknown][];

declare global {
  interface Window {
    calls: Calls;
    /** Whether the user allows new servers. */
    allow: boolean;
    local: LocalState;
  }
}

/** A stand-in for the app, whose own tests are in desktop/src. It pairs for real. */
function app(): void {
  const state: LocalState = {
    version: 1,
    computer: null,
    problem: null,
    servers: [],
    control: { enabled: false, obstacle: null },
  };
  window.local = state;
  const find = (name: string) => state.servers.find((one) => one.name === name);
  window.calls = [];
  window.allow = true;
  const invoke = async (command: string, input: object = {}) => {
    const given = input as Record<string, unknown>;
    if (command !== "state") {
      window.calls.push([command, input]);
    }
    switch (command) {
      case "state":
        return structuredClone(state);
      case "pair": {
        const response = await fetch("/api/computers/pair", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "X-Requested-With": "llama-chat",
          },
          body: JSON.stringify({ code: given["code"], name: "laptop" }),
        });
        if (!response.ok) {
          throw "The code does not work.";
        }
        state.computer = "laptop";
        return null;
      }
      case "add_server": {
        const { name, command, url } = given["server"] as NewServer;
        if (!window.allow) {
          return false;
        }
        if (find(name)) {
          throw `There is a server "${name}" already.`;
        }
        state.servers.push({
          name,
          about: command ?? new URL(url ?? "").hostname,
          disabled: false,
          status: "waiting",
          reason: "the program was not found",
        });
        return true;
      }
      case "remove_server":
        state.servers = state.servers.filter(
          ({ name }) => name !== given["name"],
        );
        return null;
      case "set_disabled": {
        const server = find(String(given["name"]));
        if (server) {
          server.disabled = given["disabled"] === true;
          server.status = server.disabled ? null : "connected";
          server.reason = "";
        }
        return null;
      }
      case "set_control":
        if (!window.allow) {
          return false;
        }
        state.control = { enabled: given["enabled"] === true, obstacle: null };
        return true;
      case "login":
        return { code: "made-up", verifier: "made-up" };
      default:
        return null;
    }
  };
  window.__TAURI__ = { core: { invoke } };
}

const test = base.extend({
  page: async ({ page }, use) => {
    await page.addInitScript(app);
    await use(page);
  },
});

const calls = (page: Page): Promise<Calls> => page.evaluate(() => window.calls);
const dialog = (page: Page) =>
  page.getByRole("dialog", { name: "Your computers" });
const servers = (page: Page) =>
  dialog(page).getByRole("list", { name: "MCP servers on this computer" });

async function open(page: Page): Promise<void> {
  await page.getByRole("button", { name: /^Tools/ }).click();
  await page
    .getByRole("group", { name: "Tools" })
    .getByRole("button", { name: /computer/ })
    .click();
}

async function add(page: Page, name: string, command: string): Promise<void> {
  const button = dialog(page).getByRole("button", {
    name: "Add an MCP server",
  });
  await button.click();
  await dialog(page).getByLabel("Name", { exact: true }).fill(name);
  await dialog(page).getByLabel("Command").fill(command);
}

const submit = (page: Page): Promise<void> =>
  dialog(page).getByRole("button", { name: "Add", exact: true }).click();

test("the app connects this computer without a terminal", async ({ page }) => {
  await open(page);
  const connect = dialog(page).getByRole("button", {
    name: "Connect this computer",
  });
  await connect.click();
  await expect(dialog(page)).toContainText("It is called laptop");
  await expect(connect).toBeHidden();
  const computers = dialog(page).getByRole("list", { name: "Computers" });
  await expect(computers).toContainText("laptop");

  // Without it, the app has to connect again.
  await computers.getByRole("button", { name: "Remove" }).click();
  await computers.getByRole("button", { name: "Remove for good" }).click();
  await expect(connect).toBeVisible();
});

test("the user manages the servers of this computer", async ({ page }) => {
  await open(page);
  await add(page, "blender", `uvx "mcp for blender" --port 1`);
  await dialog(page).getByLabel("Variables").fill("A=b=c\n");
  await submit(page);
  await expect(servers(page)).toContainText("the program was not found");
  expect((await calls(page)).at(-1)).toEqual([
    "add_server",
    {
      server: {
        name: "blender",
        command: "uvx",
        args: ["mcp for blender", "--port", "1"],
        env: { A: "b=c" },
      },
    },
  ]);

  const box = servers(page).getByRole("checkbox", { name: "blender" });
  await box.click();
  await expect(box).not.toBeChecked();
  await expect(servers(page)).not.toContainText("not found");
  await box.click();
  await expect(box).toBeChecked();
  await expect(servers(page)).toContainText("Connected");

  await servers(page).getByRole("button", { name: "Remove blender" }).click();
  await servers(page).getByRole("button", { name: "Remove for good" }).click();
  await expect(servers(page)).toBeHidden();
});

test("nothing is added without the consent of the user", async ({ page }) => {
  await page.evaluate(() => (window.allow = false));
  await open(page);
  await add(page, "blender", "uvx 'a");
  await submit(page);
  await expect(dialog(page).getByRole("alert")).toContainText("no end");
  expect(await calls(page)).toEqual([]);

  await dialog(page).getByLabel("Command").fill("uvx a");
  await submit(page);
  await expect.poll(() => calls(page)).toHaveLength(1);
  // What the user has written is still there.
  await expect(dialog(page).getByLabel("Command")).toHaveValue("uvx a");
  await expect(servers(page)).toBeHidden();
});

test("models control the computer only if the user wants it", async ({
  page,
}) => {
  await open(page);
  const box = dialog(page).getByRole("checkbox", { name: /Let models use/ });
  await expect(box).not.toBeChecked();
  await page.evaluate(() => (window.allow = false));
  await box.click();
  await expect.poll(() => calls(page)).toHaveLength(1);
  await expect(box).toBeEnabled();
  await expect(box).not.toBeChecked();

  await page.evaluate(() => (window.allow = true));
  await box.click();
  await expect(box).toBeChecked();
  expect((await calls(page)).at(-1)).toEqual([
    "set_control",
    { enabled: true },
  ]);
  await box.click();
  await expect(box).not.toBeChecked();

  await page.evaluate(() => {
    window.local.control = { enabled: false, obstacle: "There is no portal" };
  });
  await expect(dialog(page)).toContainText("There is no portal");
  await expect(box).toBeDisabled();

  // An app from before.
  await page.evaluate(() => {
    delete window.local.control;
  });
  await expect(box).toBeHidden();
  await expect(dialog(page)).toContainText("Connect this computer");
});

test("single sign-on goes through the browser of the user", async ({
  page,
  user,
}) => {
  await page.route("**/auth/options", (route) =>
    route.fulfill({ json: { sso: "Log in with Rauthy" } }),
  );
  await page.context().clearCookies();
  await page.reload();
  const button = page.getByRole("button", { name: "Log in with Rauthy" });
  await button.click();
  // The server does not know this code.
  await expect(page.getByRole("alert")).toContainText("took too long");
  expect(await calls(page)).toEqual([["login", {}]]);

  await page.route("**/auth/app", async (route) => {
    // The cookie of the answer is for the page as well.
    await page.request.post("/auth/login", {
      headers: { "X-Requested-With": "llama-chat" },
      data: { username: user, password: "right" },
    });
    await route.fulfill({ status: 204 });
  });
  await button.click();
  await expect(page.getByLabel("Message", { exact: true })).toBeVisible();
  await expect(button).toBeHidden();
});

base("a browser has nothing of the app", async ({ page }) => {
  await open(page);
  await expect(dialog(page)).toContainText("desktop app");
  await expect(dialog(page)).not.toContainText("This computer");
});
