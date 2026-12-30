import type { Locator, Page } from "@playwright/test";

import { PNG } from "./answers.ts";
import { answers, expect, list, say, stop, test } from "./setup.ts";

const cat = { name: "cat.png", mimeType: "image/png", buffer: PNG };

const mode = (page: Page, name: string) =>
  page.getByRole("radio", { name, exact: true });
const attached = (page: Page) =>
  page.getByRole("list", { name: "Attached pictures" }).getByRole("listitem");
const widthOf = (picture: Locator) =>
  picture.evaluate((img: HTMLImageElement) => img.naturalWidth);

async function attach(page: Page, ...files: (typeof cat)[]): Promise<void> {
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Attach pictures" }).click();
  await (await chooser).setFiles(files);
}

test("makes pictures and goes on with one", async ({ page }) => {
  const violations: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error") {
      violations.push(message.text());
    }
  });
  await mode(page, "Image").check();
  await expect(page.getByLabel("Model")).toHaveValue("painter");
  await page.getByLabel("Number").selectOption("2 pictures");
  await say(page, "A cat");
  const pictures = answers(page).getByRole("img");
  await expect(pictures).toHaveCount(2);
  await expect.poll(() => widthOf(pictures.first())).toBe(8);
  await expect(page).toHaveTitle("A cat");

  await answers(page).getByRole("button", { name: "Use" }).first().click();
  await expect(attached(page)).toHaveCount(1);
  await page.getByLabel("Model").selectOption("upscaler");
  await page.getByLabel("Number").selectOption("1 picture");
  // Upscaling needs no text.
  await page.getByRole("button", { name: "Send" }).click();
  await expect(answers(page)).toHaveCount(2);
  await expect(answers(page).last().getByRole("img")).toHaveCount(1);
  await expect(attached(page)).toHaveCount(0);

  await page.reload();
  await expect(page.getByRole("img", { name: /^picture-/ })).toHaveCount(4);
  await mode(page, "Image").check();
  await expect(page.getByLabel("Model")).toHaveValue("upscaler");
  await expect(page.getByText("needs a picture")).toBeVisible();
  await mode(page, "Chat").check();
  await expect(page.getByLabel("Model")).toHaveValue("alpha");
  expect(violations).toEqual([]);
});

test("shows pictures to a chat model", async ({ page }) => {
  await attach(page, cat, { ...cat, name: "dog.png" });
  await expect(attached(page)).toHaveCount(2);
  await page.getByRole("button", { name: "Remove dog.png" }).click();
  // Pasted, and dropped.
  for (const kind of ["paste", "drop"]) {
    await page.evaluate(
      ([base64 = "", kind = ""]) => {
        const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
        const data = new DataTransfer();
        data.items.add(new File([bytes], `${kind}.png`, { type: "image/png" }));
        const options = { bubbles: true, cancelable: true };
        const event =
          kind === "paste"
            ? new ClipboardEvent(kind, { ...options, clipboardData: data })
            : new DragEvent(kind, { ...options, dataTransfer: data });
        document.querySelector("textarea")?.dispatchEvent(event);
      },
      [PNG.toString("base64"), kind],
    );
  }
  await expect(attached(page)).toHaveCount(3);
  await say(page, "look");
  await expect(answers(page)).toContainText("sees 3: look");
  const mine = page.getByRole("article", { name: "You" });
  const check = async (): Promise<void> => {
    await expect(mine.getByRole("img")).toHaveCount(3);
    const first = mine.getByRole("img", { name: "cat.png" });
    await expect.poll(() => widthOf(first)).toBe(8);
    await expect(mine.getByRole("button", { name: "Use" })).toHaveCount(3);
  };
  await check();
  await page.reload();
  await check();
});

test("photos become smaller, and other files are refused", async ({ page }) => {
  const photo = await page.evaluate(async () => {
    const canvas = document.createElement("canvas");
    [canvas.width, canvas.height] = [4000, 1000];
    canvas.getContext("2d")?.fillRect(0, 0, 4000, 1000);
    return canvas.toDataURL("image/jpeg").split(",")[1] ?? "";
  });
  const buffer = Buffer.from(photo, "base64");
  await attach(page, { name: "p.jpg", mimeType: "image/jpeg", buffer });
  const preview = attached(page).getByRole("img");
  await expect.poll(() => widthOf(preview)).toBe(2048);
  await attach(page, {
    name: "a.png",
    mimeType: "image/png",
    buffer: Buffer.from("no picture"),
  });
  await expect(page.getByRole("alert")).toContainText("Only PNG");
  await attach(page, cat, cat, cat, cat);
  await expect(page.getByRole("alert")).toContainText("4 pictures");
  await expect(attached(page)).toHaveCount(4);
});

test("a picture can be stopped and tried again", async ({ page }) => {
  await mode(page, "Image").check();
  await say(page, "slow");
  await stop(page).click();
  await expect(answers(page)).toHaveCount(0);
  await expect(page.getByText("has no answer")).toBeVisible();
  await expect(page.getByRole("button", { name: "Try again" })).toBeVisible();
});

test("a wheel turns until a picture is there", async ({ page }) => {
  const status = answers(page).getByRole("status");
  const wheel = status.locator(".wheel");
  await say(page, "draw slow");
  await expect(status).toHaveText("The picture is being made…");
  await expect(wheel).toBeVisible();
  await stop(page).click();
  await expect(answers(page)).toContainText("failed");
  await expect(status).toHaveCount(0);

  await mode(page, "Image").check();
  await say(page, "slow");
  await expect(status).toHaveText("The picture is being made…");
  await expect(wheel).toBeVisible();
  await stop(page).click();
  await expect(status).toHaveCount(0);

  await attach(page, cat);
  await expect(attached(page)).toHaveCount(1);
  await say(page, "slow");
  await expect(status).toHaveText("The picture is being edited…");
  await page.emulateMedia({ reducedMotion: "reduce" });
  const animation = wheel.evaluate((node) => getComputedStyle(node).animation);
  expect(await animation).toContain("fade");
  await stop(page).click();
  await expect(status).toHaveCount(0);
});

test("goes to the wheel also right after a click", async ({ page }) => {
  for (const count of [1, 2]) {
    await say(page, "markdown");
    await expect(answers(page)).toHaveCount(count);
    await expect(stop(page)).toBeHidden();
  }
  await mode(page, "Image").check();
  await answers(page)
    .last()
    .click({ position: { x: 5, y: 5 } });
  await say(page, "slow");
  const wheel = page.locator(".wheel");
  await expect(wheel).toBeAttached();
  await expect(wheel).toBeInViewport({ ratio: 1 });
});

test("says when the storage is full", async ({ page }) => {
  // What follows the picture does not matter for browsers, but for its size.
  const buffer = Buffer.concat([PNG, Buffer.alloc(3 << 20)]);
  const input = page.locator('input[type="file"]');
  await input.setInputFiles({ ...cat, buffer });
  await expect(attached(page)).toHaveCount(1);
  await say(page, "look 1");
  await expect(answers(page)).toContainText("sees 1");
  await input.setInputFiles(cat);
  await expect(attached(page)).toHaveCount(1);
  await say(page, "look 2");
  await expect(page.getByRole("alert")).toContainText("storage is full");
  // Nothing is lost, and text still works.
  const message = page.getByLabel("Message", { exact: true });
  await expect(message).toHaveValue("look 2");
  await page.getByRole("button", { name: "Remove cat.png" }).click();
  await message.fill("look 3");
  await page.keyboard.press("Enter");
  await expect(answers(page).last()).toContainText("sees 0");
});

test("the chat model has a tool for pictures", async ({ page }) => {
  await say(page, "draw");
  await expect(answers(page)).toContainText("media › make_image");
  await expect(answers(page).getByRole("img")).toHaveCount(1);
  await expect(answers(page)).toContainText("is picture 1.]");
});

test("a video goes on without the page", async ({ page }) => {
  await mode(page, "Video").check();
  await page.getByLabel("Length").selectOption("5 seconds");
  await say(page, "waves");
  const progress = page.getByRole("group", { name: "Video in progress" });
  await expect(progress).toContainText("40 %");
  // The conversation is not blocked, and leaving asks nothing.
  await expect(page.getByRole("button", { name: "Send" })).toBeVisible();
  await page.reload();
  const film = page.locator("video");
  await expect(film).toBeVisible({ timeout: 10_000 });
  const width = () =>
    film.evaluate((node: HTMLVideoElement) => node.videoWidth);
  await expect.poll(width).toBe(64);
  await film.evaluate((node: HTMLVideoElement) => {
    node.muted = true;
    return node.play();
  });
  const started = page.waitForEvent("download");
  await page.getByRole("link", { name: "Download video" }).click();
  expect((await started).suggestedFilename()).toBe("video.webm");
});

test("a video can be cancelled", async ({ page }) => {
  await mode(page, "Video").check();
  await say(page, "endless");
  await page.getByRole("button", { name: "Cancel video" }).click();
  await expect(answers(page)).toContainText("was cancelled");
  await page.reload();
  await expect(answers(page)).toContainText("was cancelled");
  await expect(list(page).getByRole("link", { name: "endless" })).toBeVisible();
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 375, height: 667 }, hasTouch: true });

  test("the message box fits", async ({ page }) => {
    await mode(page, "Image").check();
    await attach(page, cat, cat, cat, cat);
    await expect(attached(page)).toHaveCount(4);
    const send = page.getByRole("button", { name: "Send" });
    await expect(send).toBeInViewport({ ratio: 1 });
    const width = await page.evaluate(
      () => document.documentElement.scrollWidth,
    );
    expect(width).toBe(375);
  });
});
