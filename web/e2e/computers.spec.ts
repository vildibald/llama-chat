import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import type { Page } from "@playwright/test";

import { answers, expect, list, login, say, stop, test as base } from "./setup";

const PROGRAM = "../target/debug/llama-chat-connect";
const APP = join(import.meta.dirname, "app.ts");
const TOOL = "call pc-app__run_code";

const toolsMenu = (page: Page) => page.getByRole("group", { name: "Tools" });
const question = (page: Page) =>
  page.getByRole("group", { name: "Permission for run_code" });
const dialog = (page: Page) =>
  page.getByRole("dialog", { name: "Your computers" });

async function openTools(page: Page): Promise<void> {
  const button = page.getByRole("button", { name: /^Tools/ });
  if ((await button.getAttribute("aria-expanded")) === "false") {
    await button.click();
  }
}

/** Follows the steps of the page on this computer. */
async function connect(page: Page, dir: string): Promise<ChildProcess> {
  await openTools(page);
  await toolsMenu(page)
    .getByRole("button", { name: /computer/ })
    .click();
  await dialog(page).getByRole("button", { name: "Show the steps" }).click();
  const command = await dialog(page).getByLabel("Connect", { exact: true });
  const [url, code] = ((await command.textContent()) ?? "")
    .trim()
    .split(" ")
    .slice(-2);
  const run = (...command: string[]): void => {
    execFileSync(PROGRAM, ["--dir", dir, ...command]);
  };
  run("pair", url ?? "", code ?? "", "--name", "pc");
  run("add", "app", "--", process.execPath, APP);
  const program = spawn(PROGRAM, ["--dir", dir, "run"], { stdio: "ignore" });
  const computers = dialog(page).getByRole("list", { name: "Computers" });
  await expect(computers).toContainText("pc-app", { timeout: 10_000 });
  await expect(computers).not.toContainText("starting", { timeout: 10_000 });
  await dialog(page).getByRole("button", { name: "Close" }).click();
  await page.keyboard.press("Escape");
  return program;
}

/** With a computer that is connected. */
const test = base.extend<{ computer: ChildProcess }>({
  computer: async ({ page }, use) => {
    const dir = mkdtempSync(join(tmpdir(), "llama-chat-connect-"));
    const program = await connect(page, dir);
    await use(program);
    program.kill();
    rmSync(dir, { recursive: true });
  },
});

test("a tool of the own computer runs once the user allows it", async ({
  page,
  computer,
  browser,
}) => {
  expect(computer.exitCode).toBeNull();
  // The two tools count without opening the menu.
  await expect(
    page.getByRole("button", { name: "Tools, 18 on" }),
  ).toBeVisible();
  await openTools(page);
  await expect(toolsMenu(page).getByLabel("pc-app")).toBeChecked();
  await expect(toolsMenu(page).getByLabel("run_code")).toBeChecked();
  await page.keyboard.press("Escape");

  await say(page, TOOL);
  await expect(question(page)).toContainText("run_code on your computer pc");
  await expect(question(page)).toContainText("import bpy");
  // All of the code shows, without scrolling in it.
  const code = question(page).locator("pre");
  await expect(code).toContainText("bpy.end()");
  const hidden = await code.evaluate((e) => e.scrollHeight - e.clientHeight);
  expect(hidden).toBe(0);
  await expect(list(page)).toContainText("Waits for you");
  await question(page).getByRole("button", { name: "Allow once" }).click();
  await expect(answers(page)).toContainText("run_code ran");
  await expect(question(page)).toBeHidden();
  await expect(list(page)).not.toContainText("Waits for you");

  // Another user has nothing of it.
  const other = await browser.newPage();
  await login(other, `u-${Date.now()}`);
  await openTools(other);
  await expect(toolsMenu(other)).toContainText("Connect a computer");
  await expect(toolsMenu(other)).not.toContainText("pc-app");
  await other.close();
});

test("the user can deny a tool, and stop while it asks", async ({
  page,
  computer: _computer,
}) => {
  await say(page, TOOL);
  await question(page).getByRole("button", { name: "Deny" }).click();
  await expect(question(page)).toBeHidden();
  await expect(answers(page)).toContainText("did not allow it");
  await expect(stop(page)).toBeHidden();

  await say(page, TOOL);
  await expect(question(page)).toBeVisible();
  await stop(page).click();
  await expect(question(page)).toBeHidden();
  await expect(answers(page).last()).toContainText("failed");
});

test("always is until the user takes it back", async ({
  page,
  computer: _computer,
}) => {
  await say(page, TOOL);
  await question(page).getByRole("button", { name: "Always allow" }).click();
  await expect(answers(page).last()).toContainText("read ");
  await say(page, TOOL);
  await expect(answers(page).last()).toContainText("read ");
  await expect(answers(page)).toHaveCount(2);

  await openTools(page);
  await toolsMenu(page).getByRole("button", { name: "Your computers" }).click();
  await expect(dialog(page)).toContainText("Always allowed: pc-app › run_code");
  await dialog(page).getByRole("button", { name: "Ask again" }).click();
  await expect(dialog(page)).not.toContainText("Always allowed");
  await dialog(page).getByRole("button", { name: "Close" }).click();
  await page.keyboard.press("Escape");
  await say(page, TOOL);
  await expect(question(page)).toBeVisible();
});

test("YOLO mode runs everything, and is always visible", async ({
  page,
  computer: _computer,
}) => {
  await say(page, TOOL);
  await expect(question(page)).toBeVisible();
  await openTools(page);
  await toolsMenu(page).getByLabel("YOLO mode").check();
  // Also what waits already.
  await expect(question(page)).toBeHidden();
  await expect(answers(page)).toContainText("run_code ran");
  await expect(stop(page)).toBeHidden();

  await page.reload();
  const note = page.getByText("YOLO mode: the tools");
  await expect(note).toBeVisible();
  await say(page, TOOL);
  await expect(answers(page).last()).toContainText("read ");
  await expect(answers(page)).toHaveCount(2);
  await page.getByRole("button", { name: "Switch off" }).click();
  await expect(note).toBeHidden();
  await say(page, TOOL);
  await expect(question(page)).toBeVisible();
});

test("a computer can be gone, and removed", async ({ page, computer }) => {
  computer.kill();
  await openTools(page);
  await toolsMenu(page).getByRole("button", { name: "Your computers" }).click();
  await expect(dialog(page)).toContainText("Not connected since");
  await dialog(page).getByRole("button", { name: "Remove" }).click();
  await dialog(page).getByRole("button", { name: "Remove for good" }).click();
  await expect(
    dialog(page).getByRole("list", { name: "Computers" }),
  ).toBeHidden();
});

base.describe("on a phone", () => {
  base.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  base("the steps and the question fit", async ({ page }) => {
    const dir = mkdtempSync(join(tmpdir(), "llama-chat-connect-"));
    const program = await connect(page, dir);
    await say(page, TOOL);
    await question(page).getByRole("button", { name: "Allow once" }).tap();
    await expect(answers(page)).toContainText("run_code ran");
    const width = await page.evaluate(() => document.body.scrollWidth);
    expect(width).toBeLessThanOrEqual(390);
    program.kill();
    rmSync(dir, { recursive: true });
  });
});
