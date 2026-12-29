import { readFile } from "node:fs/promises";

import type { Page } from "@playwright/test";

import { answers, expect, login, say, test as withUser } from "./setup.ts";

const test = withUser.extend<{ files: undefined }>({
  /** A conversation with all files. */
  files: [
    async ({ page }, use) => {
      await say(page, "use office");
      await expect(answers(page)).toContainText("Costs.xlsx");
      await use(undefined);
    },
    { auto: true },
  ],
});

const dialog = (page: Page, name: string) => page.getByRole("dialog", { name });

async function open(page: Page, name: string) {
  await page.getByRole("button", { name: `Preview ${name}` }).click();
  await expect(dialog(page, name)).toContainText("can look different");
  return page.frameLocator("iframe");
}

function errorsOf(page: Page): string[] {
  const errors: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error") {
      errors.push(message.text());
    }
  });
  page.on("pageerror", (error) => errors.push(error.message));
  return errors;
}

test("shows a workbook with its results", async ({ page }) => {
  const errors = errorsOf(page);
  const frame = await open(page, "Costs.xlsx");
  await expect(frame.getByRole("cell", { name: "2026-01-15" })).toBeVisible();
  const row = frame.getByRole("row", { name: /2026-01-15/ });
  await expect(row).toContainText("1,698.60 €");
  // The sum, which is not in the file.
  const last = frame.getByRole("row").last();
  await expect(last).toContainText("18,531.65 €");
  await frame.getByRole("button", { name: "Štvrťroky" }).click();
  await expect(frame.getByRole("cell", { name: "14.3%" })).toBeVisible();
  await expect(frame.getByText("Charts are only in the file.")).toBeVisible();

  const started = page.waitForEvent("download");
  await dialog(page, "Costs.xlsx")
    .getByRole("link", { name: "Download" })
    .click();
  const path = await (await started).path();
  expect((await readFile(path)).subarray(0, 2).toString()).toBe("PK");
  await page.getByRole("button", { name: "Close" }).click();
  await expect(dialog(page, "Costs.xlsx")).toBeHidden();
  await expect(page.locator("iframe")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("shows a document", async ({ page }) => {
  const errors = errorsOf(page);
  const frame = await open(page, "Letter.docx");
  await expect(frame.getByText("Správa o projekte")).toBeVisible();
  await expect(frame.getByRole("cell", { name: "4 800 €" })).toBeVisible();
  const bullet = await frame
    .getByText("Klient protokolu MCP")
    .locator("xpath=..")
    .evaluate((item) => getComputedStyle(item, "::before").content);
  expect(bullet).toContain("•");
  // The usual style, and one that has an old twin for letters.
  const look = (text: string) =>
    frame.getByText(text).evaluate((part) => {
      const { fontFamily, color } = getComputedStyle(part);
      return `${fontFamily} ${color}`;
    });
  expect(await look("Projekt je")).toContain("Calibri");
  expect(await look("Zhrnutie")).toContain("rgb(31, 78, 121)");
  // Also from inside the frame.
  await frame.getByText("Zhrnutie").click();
  await page.keyboard.press("Escape");
  await expect(dialog(page, "Letter.docx")).toBeHidden();
  expect(errors).toEqual([]);
});

test("shows slides with charts", async ({ page }) => {
  const errors = errorsOf(page);
  const frame = await open(page, "Talk.pptx");
  await expect(frame.getByText("Výsledky 2026")).toBeVisible();
  const title = frame.getByText("Tržby podľa štvrťrokov");
  // Slides are only drawn when they come near.
  await expect(async () => {
    await frame.locator(".slides").hover();
    await page.mouse.wheel(0, 600);
    await expect(title).toBeInViewport({ timeout: 200 });
  }).toPass();
  await expect(frame.locator("canvas, svg").first()).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog(page, "Talk.pptx")).toBeHidden();
  expect(errors).toEqual([]);
});

test("a file that is broken", async ({ page }) => {
  await page.getByRole("button", { name: "Preview Broken.docx" }).click();
  const alert = dialog(page, "Broken.docx").getByRole("alert");
  await expect(alert).toContainText("cannot be shown");
  await expect(page.getByRole("link", { name: "Download" })).toBeVisible();
});

test("a file that attacks", async ({ page }) => {
  const frame = await open(page, "Attack.docx");
  const link = frame.getByRole("link", { name: "Press me" });
  await link.click();
  await link.click({ button: "middle" });
  // Its styles are part of the page, but load nothing.
  await expect(frame.getByText("Správa o projekte")).toBeVisible();
  const inFrame = await frame.locator("body").evaluate(async () => ({
    background: getComputedStyle(document.body).backgroundImage,
    origin: self.origin,
    api: await fetch("/api/models").then(
      () => "open",
      () => "shut",
    ),
  }));
  expect(inFrame.background).toContain("/leak");
  expect(inFrame).toMatchObject({ origin: "null", api: "shut" });
  expect(await page.evaluate(() => "hacked" in window)).toBe(false);
  expect(page.context().pages()).toHaveLength(1);
  // Playwright also reports requests that the browser has blocked.
  const leaks = await page.request.get("http://127.0.0.1:18090/leaks");
  expect((await leaks.json()) as string[]).toEqual([]);
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 375, height: 667 }, hasTouch: true });

  test("a document fits", async ({ page }) => {
    const frame = await open(page, "Letter.docx");
    const cell = frame.getByRole("cell", { name: "4 800 €" });
    await cell.scrollIntoViewIfNeeded();
    await expect(cell).toBeInViewport({ ratio: 1 });
    // The left edge, too.
    const text = frame.getByText("Zhrnutie");
    await text.scrollIntoViewIfNeeded();
    const { x = 0 } = (await text.boundingBox()) ?? {};
    expect(x).toBeGreaterThan(20);
    await expect(page.getByRole("button", { name: "Close" })).toBeInViewport({
      ratio: 1,
    });
  });
});

withUser("from the login to a document", async ({ page, context }) => {
  await context.clearCookies();
  const bodies: Promise<string>[] = [];
  const urls: string[] = [];
  page.on("response", (response) => {
    urls.push(response.url());
    bodies.push(response.text().catch(() => ""));
  });
  await login(page, `journey-${Date.now()}`);
  await say(page, "Hello");
  await expect(answers(page)).toContainText("read 1: Hello");
  await page.getByRole("radio", { name: "Image" }).check();
  await say(page, "A cat");
  await expect(answers(page).last().getByRole("img")).toBeVisible();
  await page.getByRole("radio", { name: "Chat" }).check();
  await say(page, "use office");
  await expect(answers(page).last()).toContainText("Costs.xlsx");
  await expect(page.getByRole("button", { name: "Stop" })).toBeHidden();
  const frame = await open(page, "Costs.xlsx");
  await expect(frame.getByRole("cell", { name: "2026-01-15" })).toBeVisible();
  const started = page.waitForEvent("download");
  await dialog(page, "Costs.xlsx")
    .getByRole("link", { name: "Download" })
    .click();
  expect((await started).suggestedFilename()).toBe("Costs.xlsx");

  const text = (await Promise.all(bodies)).join("\n") + urls.join("\n");
  expect(text).toContain("alpha");
  expect(text).not.toMatch(/sk-llb|llb-token|18080/);
});
