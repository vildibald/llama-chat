import type { FileChooser, Page } from "@playwright/test";

import { PNG } from "./answers.ts";
import { answers, expect, say, test } from "./setup.ts";

const attached = (page: Page) =>
  page.getByRole("list", { name: "Attached files" }).getByRole("listitem");
const question = (page: Page) =>
  page.getByRole("article", { name: "You" }).last();
const sheet = "../services/chat-docs/samples/sample.xlsx";
const text = (name: string, content: string) => ({
  name,
  mimeType: "",
  buffer: Buffer.from(content),
});

type Files = Parameters<FileChooser["setFiles"]>[0];

async function attach(page: Page, files: Files): Promise<void> {
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Attach files" }).click();
  await (await chooser).setFiles(files);
}

test("the model reads a file", async ({ page }) => {
  await attach(page, [
    text("shopping list.md", "Tea, bread"),
    text("other.txt", "x"),
  ]);
  await expect(attached(page)).toHaveCount(2);
  await page.getByRole("button", { name: "Remove other.txt" }).click();
  await expect(attached(page)).toHaveText(["shopping list.md"]);
  await say(page, "What is on it?");
  await expect(attached(page)).toHaveCount(0);
  await expect(answers(page)).toContainText("Tea, bread");
  await expect(answers(page)).not.toContainText("other.txt");

  await page.reload();
  const link = question(page).getByRole("link", {
    name: "shopping list.md 10 byte",
  });
  const started = page.waitForEvent("download");
  await link.click();
  expect((await started).suggestedFilename()).toBe("shopping list.md");
});

test("a workbook and a picture go together", async ({ page }) => {
  await attach(page, sheet);
  await attach(page, { name: "cat.png", mimeType: "image/png", buffer: PNG });
  await expect(attached(page)).toHaveCount(2);
  await say(page, "look");
  await expect(answers(page)).toContainText("sees 1: look");
  await expect(answers(page)).toContainText("The sum is 7.");
  await expect(question(page).getByRole("img")).toHaveCount(1);
  await page.getByRole("button", { name: "Preview sample.xlsx" }).click();
  await expect(
    page.frameLocator("iframe").getByRole("cell", { name: "2026-01-15" }),
  ).toBeVisible();
});

test("a file alone is enough", async ({ page }) => {
  await attach(page, text("plan.txt", "Go"));
  await page.getByRole("button", { name: "Send" }).click();
  await expect(answers(page)).toContainText("Go");
  await expect(page).toHaveTitle("plan.txt");
});

test("a file that cannot be used changes nothing", async ({ page }) => {
  await attach(page, text("broken.pdf", "%PDF-1.4"));
  await say(page, "Read");
  const alert = page.getByRole("alert");
  await expect(alert).toContainText("broken.pdf: It is damaged.");
  await expect(attached(page)).toHaveCount(1);
  const input = page.getByLabel("Message", { exact: true });
  await expect(input).toHaveValue("Read");
  await expect(page.getByRole("article")).toHaveCount(0);

  await page.getByRole("button", { name: "Remove broken.pdf" }).click();
  await attach(
    page,
    ["1", "2", "3", "4", "5"].map((name) => text(name, name)),
  );
  await expect(alert).toContainText("4 files");
  await expect(attached(page)).toHaveCount(4);
  await attach(page, {
    ...text("large", ""),
    buffer: Buffer.alloc(21 << 20, "a"),
  });
  await expect(alert).toContainText("4 files");
  await page.getByRole("button", { name: "Remove 1" }).click();
  await attach(page, {
    ...text("large", ""),
    buffer: Buffer.alloc(21 << 20, "a"),
  });
  await expect(alert).toContainText("20 MB");
  await expect(attached(page)).toHaveCount(3);
});

test("files can be pasted", async ({ page }) => {
  await page.getByLabel("Message", { exact: true }).evaluate((input) => {
    const clipboardData = new DataTransfer();
    clipboardData.items.add(new File(["Tea"], "a.txt"));
    input.dispatchEvent(
      new ClipboardEvent("paste", { clipboardData, bubbles: true }),
    );
  });
  await expect(attached(page)).toHaveText(["a.txt"]);
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 375, height: 667 }, hasTouch: true });

  test("files with long names fit", async ({ page }) => {
    const name = `${"long_name_".repeat(8)}.txt`;
    await attach(page, [text(name, "a"), text("b.txt", "b"), text("c", "c")]);
    await expect(attached(page)).toHaveCount(3);
    const fits = () =>
      page.evaluate(
        () => document.documentElement.scrollWidth <= window.innerWidth,
      );
    expect(await fits()).toBe(true);
    await say(page, "Hi");
    await expect(question(page).getByRole("link")).toHaveCount(3);
    expect(await fits()).toBe(true);
  });
});
