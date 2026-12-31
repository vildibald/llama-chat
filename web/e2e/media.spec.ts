import type { Locator, Page } from "@playwright/test";

import { PNG } from "./answers.ts";
import { answers, expect, list, openModels, say, stop, test } from "./setup.ts";

const cat = { name: "cat.png", mimeType: "image/png", buffer: PNG };

const attached = (page: Page) =>
  page.getByRole("list", { name: "Attached files" }).getByRole("listitem");
const widthOf = (picture: Locator) =>
  picture.evaluate((img: HTMLImageElement) => img.naturalWidth);

async function attach(page: Page, ...files: (typeof cat)[]): Promise<void> {
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Attach files" }).click();
  await (await chooser).setFiles(files);
}

test("makes pictures and goes on with one", async ({ page }) => {
  const violations: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error") {
      violations.push(message.text());
    }
  });
  await say(page, "draw");
  const pictures = answers(page).getByRole("img");
  await expect(pictures).toHaveCount(1);
  await expect.poll(() => widthOf(pictures.first())).toBe(8);
  await expect(stop(page)).toBeHidden();

  await answers(page).getByRole("button", { name: "Use" }).click();
  await expect(attached(page)).toHaveCount(1);
  await say(page, "change it");
  await expect(answers(page)).toHaveCount(2);
  await expect(answers(page).last()).toContainText("media › edit_image");
  await expect(answers(page).last().getByRole("img")).toHaveCount(1);
  await expect(attached(page)).toHaveCount(0);

  await page.reload();
  await expect(page.getByRole("img", { name: /^picture-/ })).toHaveCount(3);
  expect(violations).toEqual([]);
});

test("the user chooses the models for pictures", async ({ page }) => {
  const { image, video } = await openModels(page);
  await expect(image.getByLabel("Automatic")).toBeChecked();
  await expect(image.getByRole("radio")).toHaveCount(4);
  await expect(image).toContainText("upscaler only changes pictures");
  // There is only one for videos, so there is nothing to choose.
  await expect(video).toHaveCount(0);
  await image.getByLabel("painter").check();
  await say(page, "draw");
  await expect(image).toBeHidden();
  await expect(answers(page)).toContainText("Made with painter");
  await expect(stop(page)).toBeHidden();
  const saved = page.waitForResponse(
    (response) => response.request().method() === "PATCH",
  );
  await openModels(page);
  await image.getByLabel("masker").check();
  expect((await saved).status()).toBe(200);
  // The chat model takes another one, and the page says so.
  await say(page, "change a");
  await expect(answers(page).last()).toContainText("Made with painter");
  await expect(stop(page)).toBeHidden();

  // It belongs to the conversation, and new ones begin with the last one.
  await page.reload();
  await expect(answers(page).last()).toContainText("Made with painter");
  await openModels(page);
  await expect(image.getByLabel("masker")).toBeChecked();
  await page.getByRole("link", { name: "New chat" }).click();
  await openModels(page);
  await expect(image.getByLabel("masker")).toBeChecked();
  await image.getByLabel("Automatic").check();
  await page.goBack();
  await openModels(page);
  await expect(image.getByLabel("masker")).toBeChecked();
});

test("the user chooses the model for videos", async ({ page }) => {
  await page.route("**/api/models", async (route) => {
    const response = await route.fetch();
    const { data } = (await response.json()) as { data: object[] };
    data.push({ id: "animator", can: ["make_video"], preferred: [] });
    await route.fulfill({ response, json: { data } });
  });
  await page.reload();
  const { video } = await openModels(page);
  await video.getByLabel("animator").check();
  await say(page, "Hello");
  await expect(stop(page)).toBeHidden();
  await page.reload();
  await openModels(page);
  await expect(video.getByLabel("animator")).toBeChecked();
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

test("a message waits for its pictures", async ({ page }) => {
  await page.evaluate(() => {
    const original = window.createImageBitmap.bind(window);
    const slow = async (image: ImageBitmapSource): Promise<ImageBitmap> => {
      await new Promise((resolve) => setTimeout(resolve, 1000));
      return original(image);
    };
    Object.assign(window, { createImageBitmap: slow });
  });
  const waiting = page.getByText("Waiting for the picture…");
  const send = page.getByRole("button", { name: "Send", exact: true });
  await attach(page, cat);
  await say(page, "look");
  await expect(waiting).toBeVisible();
  await expect(send).toBeDisabled();
  // Impatient users send it only once.
  await page.keyboard.press("Enter");
  await expect(answers(page)).toContainText("sees 1: look");
  await expect(waiting).toBeHidden();
  await expect(answers(page)).toHaveCount(1);

  // A picture alone is enough.
  await attach(page, cat, cat);
  await send.click();
  await expect(answers(page)).toHaveCount(2);
  const mine = page.getByRole("article", { name: "You" });
  await expect(mine.last().getByRole("img")).toHaveCount(2);

  // Without the picture, the message may make no sense.
  const buffer = Buffer.from("no picture");
  await attach(page, { name: "a.png", mimeType: "image/png", buffer });
  await say(page, "look again");
  await expect(page.getByRole("alert")).toContainText("Only PNG");
  await expect(waiting).toBeHidden();
  await expect(mine).toHaveCount(2);
  const message = page.getByLabel("Message", { exact: true });
  await expect(message).toHaveValue("look again");
  await page.keyboard.press("Enter");
  await expect(answers(page)).toHaveCount(3);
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

test("a wheel turns until a picture is there", async ({ page }) => {
  const status = answers(page).getByRole("status");
  const wheel = status.locator(".wheel");
  await say(page, "draw slow");
  await expect(status).toHaveText("The picture is being made…");
  await expect(wheel).toBeVisible();
  await stop(page).click();
  await expect(answers(page)).toContainText("failed");
  await expect(status).toHaveCount(0);

  await attach(page, cat);
  await expect(attached(page)).toHaveCount(1);
  await say(page, "change slow");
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
  await answers(page)
    .last()
    .click({ position: { x: 5, y: 5 } });
  await say(page, "draw slow");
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
  await say(page, "film waves");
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
  await say(page, "film endless");
  await page.getByRole("button", { name: "Cancel video" }).click();
  await expect(answers(page)).toContainText("was cancelled");
  await page.reload();
  await expect(answers(page)).toContainText("was cancelled");
  await expect(
    list(page).getByRole("link", { name: "film endless" }),
  ).toBeVisible();
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 375, height: 667 }, hasTouch: true });

  test("the message box fits", async ({ page }) => {
    await attach(page, cat, cat, cat, cat);
    await expect(attached(page)).toHaveCount(4);
    const send = page.getByRole("button", { name: "Send" });
    await expect(send).toBeInViewport({ ratio: 1 });
    const width = await page.evaluate(
      () => document.documentElement.scrollWidth,
    );
    expect(width).toBe(375);
  });

  test("the buttons of the message box lie in one row", async ({ page }) => {
    const middle = async (part: Locator) => {
      const box = await part.boundingBox();
      return box ? box.y + box.height / 2 : NaN;
    };
    const models = page.getByRole("button", { name: "Models, " });
    const send = page.getByRole("button", { name: "Send" });
    await models
      .locator("span")
      .evaluate((name) => (name.textContent = "a-long-name-".repeat(9)));
    expect(await middle(send)).toBeCloseTo(await middle(models), 0);
    await expect(send).toBeInViewport({ ratio: 1 });
    const { image } = await openModels(page);
    await expect(image.getByLabel("masker")).toBeInViewport({ ratio: 1 });
  });
});
