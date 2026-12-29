import type { Page } from "@playwright/test";

import { answers, expect, say, test } from "./setup.ts";

const tool = (page: Page, name: string) =>
  page
    .getByRole("toolbar", { name: "Tools" })
    .getByRole("button", { name, exact: true });
const button = (page: Page, name: string) =>
  page.getByRole("button", { name, exact: true });
const canvas = (page: Page) => page.locator("canvas");
const pictures = (page: Page) =>
  page.getByRole("navigation", { name: "Pictures" });
const chats = (page: Page) => page.getByRole("link", { name: "Chats" });

/** Red, green, blue and alpha of a pixel. */
const pixel = (page: Page, x: number, y: number): Promise<number[]> =>
  canvas(page).evaluate(
    (element: HTMLCanvasElement, [x, y]) => [
      ...(element.getContext("2d")?.getImageData(x, y, 1, 1).data ?? []),
    ],
    [x, y] as const,
  );
const sizeOf = (page: Page) =>
  canvas(page).evaluate(
    ({ width, height }: HTMLCanvasElement) => `${width}x${height}`,
  );

/** Presses at the first point of the picture, goes through the others and lets go. */
async function drag(page: Page, ...points: [number, number][]): Promise<void> {
  const box = await canvas(page).boundingBox();
  const width = await canvas(page).evaluate((c: HTMLCanvasElement) => c.width);
  if (!box) {
    throw new Error("no picture");
  }
  const scale = box.width / width;
  for (const [index, [x, y]] of points.entries()) {
    await page.mouse.move(box.x + x * scale, box.y + y * scale, { steps: 4 });
    if (index === 0) {
      await page.mouse.down();
    }
  }
  await page.mouse.up();
}

async function create(page: Page, isWhite = true): Promise<void> {
  await page.getByRole("link", { name: "Editor" }).click();
  await page.getByLabel("Width").fill("200");
  await page.getByLabel("Height").fill("100");
  await page.getByLabel("White instead").setChecked(isWhite);
  await button(page, "Create").click();
  await expect(page).toHaveURL(/\/editor\/\w+$/);
}

async function color(page: Page, code: string): Promise<void> {
  await page.getByLabel("Color code").fill(code);
  await page.getByLabel("Color code").press("Enter");
}

test("draws with colors that let the picture through", async ({ page }) => {
  const violations: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error") {
      violations.push(message.text());
    }
  });
  await create(page);
  expect(await pixel(page, 50, 50)).toEqual([255, 255, 255, 255]);
  await color(page, "#ff000080");
  await expect(page.getByLabel("Opacity")).toHaveValue("0.5");
  // It crosses itself, and is not darker there.
  await drag(page, [20, 50], [180, 50], [100, 50], [100, 10], [100, 90]);
  const half = [255, 127, 127, 255];
  for (const [x, y] of [
    [40, 50],
    [100, 50],
    [100, 20],
  ] as const) {
    const found = await pixel(page, x, y);
    found.forEach((value, at) =>
      expect(Math.abs(value - (half[at] ?? 0))).toBeLessThan(3),
    );
  }
  expect(await pixel(page, 10, 90)).toEqual([255, 255, 255, 255]);

  await page.keyboard.press("e");
  await expect(tool(page, "Eraser")).toHaveAttribute("aria-pressed", "true");
  // The eraser has its own.
  await expect(page.getByLabel("Opacity")).toHaveValue("1");
  await drag(page, [40, 50], [60, 50]);
  expect((await pixel(page, 50, 50))[3]).toBe(0);

  await page.keyboard.press("Control+z");
  expect((await pixel(page, 50, 50))[3]).toBe(255);
  await page.keyboard.press("Control+Shift+z");
  expect((await pixel(page, 50, 50))[3]).toBe(0);

  await tool(page, "Color picker").click();
  await drag(page, [100, 20]);
  await expect(page.getByLabel("Color code")).toHaveValue(/^#ff7[ef]7[ef]$/);
  expect(violations).toEqual([]);
});

test("draws shapes and text, and blurs", async ({ page }) => {
  await create(page);
  await color(page, "#0000ff");
  await tool(page, "Rectangle").click();
  await page.getByLabel("Filled").check();
  await drag(page, [10, 10], [50, 40]);
  expect(await pixel(page, 30, 25)).toEqual([0, 0, 255, 255]);
  expect(await pixel(page, 70, 25)).toEqual([255, 255, 255, 255]);
  await tool(page, "Ellipse").click();
  await page.getByLabel("Filled").uncheck();
  await drag(page, [100, 10], [180, 90]);
  expect(await pixel(page, 140, 50)).toEqual([255, 255, 255, 255]);
  expect(await pixel(page, 101, 50)).toEqual([0, 0, 255, 255]);
  // Shift makes the arrow straight.
  await tool(page, "Arrow").click();
  await page.keyboard.down("Shift");
  await drag(page, [10, 70], [90, 74]);
  await page.keyboard.up("Shift");
  expect(await pixel(page, 40, 70)).toEqual([0, 0, 255, 255]);

  await tool(page, "Text").click();
  await color(page, "#00ff00");
  await page.getByRole("textbox", { name: "Text" }).fill("████");
  await page.getByRole("slider", { name: /^Size/ }).fill("0.5");
  await drag(page, [20, 20]);
  await expect(button(page, "Place")).toBeVisible();
  const green = async (): Promise<number> =>
    canvas(page).evaluate((element: HTMLCanvasElement) => {
      const all = element.getContext("2d")?.getImageData(0, 0, 200, 100).data;
      let count = 0;
      for (let at = 0; all && at < all.length; at += 4) {
        count += all[at] === 0 && all[at + 1] === 255 ? 1 : 0;
      }
      return count;
    });
  expect(await green()).toBeGreaterThan(200);
  await button(page, "Cancel").click();
  expect(await green()).toBe(0);
  await drag(page, [20, 20]);
  await button(page, "Place").click();
  expect(await green()).toBeGreaterThan(200);
  await button(page, "Undo").click();
  expect(await green()).toBe(0);

  await tool(page, "Blur").click();
  await page.getByLabel("Strength").fill("32");
  await drag(page, [10, 10], [60, 40]);
  const [red = 0, , blue] = await pixel(page, 48, 38);
  expect(red).toBeGreaterThan(20);
  expect(red).toBeLessThan(235);
  expect(blue).toBe(255);
});

test("crops, turns, resizes and adjusts", async ({ page }) => {
  await create(page);
  await color(page, "#800000");
  await drag(page, [50, 50], [51, 50]);
  await tool(page, "Crop").click();
  await drag(page, [30, 30], [130, 80]);
  // The corner can still be moved.
  await drag(page, [130, 80], [110, 90]);
  await expect(page.getByText("80 × 60 px")).toBeVisible();
  await button(page, "Crop").last().click();
  expect(await sizeOf(page)).toBe("80x60");
  expect((await pixel(page, 20, 20)).slice(0, 3)).toEqual([128, 0, 0]);

  await tool(page, "Resize and turn").click();
  await button(page, "Rotate").click();
  expect(await sizeOf(page)).toBe("60x80");
  expect((await pixel(page, 39, 20)).slice(0, 3)).toEqual([128, 0, 0]);
  await button(page, "Flip left and right").click();
  expect((await pixel(page, 20, 20)).slice(0, 3)).toEqual([128, 0, 0]);
  await page.getByLabel("Width").fill("120");
  await expect(page.getByLabel("Height")).toHaveValue("160");
  await button(page, "Resize").click();
  expect(await sizeOf(page)).toBe("120x160");

  await tool(page, "Adjust colors").click();
  await page.getByLabel("Brightness").fill("1.5");
  await button(page, "Apply").click();
  expect((await pixel(page, 40, 40)).slice(0, 3)).toEqual([192, 0, 0]);
  for (let step = 0; step < 5; step++) {
    await button(page, "Undo").click();
  }
  expect(await sizeOf(page)).toBe("200x100");
});

test("keeps versions, and asks before it forgets changes", async ({ page }) => {
  await create(page);
  await expect(button(page, "Save")).toBeDisabled();
  await color(page, "#ff0000");
  await drag(page, [100, 50], [110, 50]);
  await button(page, "Save").click();
  await expect(button(page, "Save")).toBeDisabled();
  await drag(page, [40, 50], [50, 50]);

  // Going to the chats and back loses nothing.
  await chats(page).click();
  await expect(page.getByLabel("Message", { exact: true })).toBeVisible();
  await page.goBack();
  expect((await pixel(page, 45, 50))[1]).toBe(0);

  const dialog = page.getByRole("dialog", { name: "Save the changes?" });
  await page.getByRole("link", { name: "New picture" }).click();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(page).toHaveURL(/\/editor\/\w+$/);
  await page.getByRole("link", { name: "New picture" }).click();
  await dialog.getByRole("button", { name: "Discard" }).click();
  await expect(page.getByText("Edit a picture")).toBeVisible();

  await pictures(page)
    .getByRole("link", { name: "Picture", exact: true })
    .click();
  await expect.poll(() => pixel(page, 105, 50)).toEqual([255, 0, 0, 255]);
  expect(await pixel(page, 45, 50)).toEqual([255, 255, 255, 255]);
  await page.reload();
  await expect.poll(() => pixel(page, 105, 50)).toEqual([255, 0, 0, 255]);

  await button(page, "Versions").click();
  const versions = page.getByRole("list", { name: "Versions" });
  await expect(versions.getByRole("listitem")).toHaveCount(2);
  await versions.getByRole("button", { name: /^Original/ }).click();
  await expect.poll(() => pixel(page, 105, 50)).toEqual([255, 255, 255, 255]);
  await button(page, "Versions").click();
  await button(page, "Delete Version 2").click();
  await expect(versions.getByRole("listitem")).toHaveCount(1);
  await expect(button(page, "Delete Original")).toHaveCount(0);

  await pictures(page).getByRole("listitem").hover();
  await button(page, "Rename Picture").click();
  await page.getByLabel("Title").fill("Plan");
  await page.keyboard.press("Enter");
  await expect(page).toHaveTitle("Plan");
  await pictures(page).getByRole("listitem").hover();
  await button(page, "Delete Plan").click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page).toHaveURL(/\/editor$/);
  await expect(pictures(page).getByRole("listitem")).toHaveCount(0);
});

test("a picture goes from the chat to the editor and back", async ({
  page,
}) => {
  await say(page, "draw");
  await expect(answers(page).getByRole("img")).toHaveCount(1);
  const address = page.url();
  await answers(page).getByRole("button", { name: "Edit" }).click();
  await expect(page).toHaveURL(/\/editor\/\w+$/);
  expect(await sizeOf(page)).toBe("8x8");
  await color(page, "#00ff00");
  await drag(page, [4, 4]);
  await button(page, "Send to chat").click();
  await expect(page).toHaveURL(address);
  const attached = page
    .getByRole("list", { name: "Attached pictures" })
    .getByRole("listitem");
  await expect(attached).toHaveCount(1);

  // An attachment is replaced.
  await attached.getByRole("button", { name: /^Edit/ }).click();
  await expect(canvas(page)).toBeVisible();
  expect(await pixel(page, 4, 4)).toEqual([0, 255, 0, 255]);
  await button(page, "Send to chat").click();
  await expect(attached).toHaveCount(1);
  await say(page, "look");
  await expect(answers(page).last()).toContainText("sees 1: look");
});

test("opens files, and makes large ones smaller", async ({ page }) => {
  await page.getByRole("link", { name: "Editor" }).click();
  const photo = await page.evaluate(() => {
    const canvas = document.createElement("canvas");
    [canvas.width, canvas.height] = [5000, 100];
    canvas.getContext("2d")?.fillRect(0, 0, 5000, 100);
    return canvas.toDataURL("image/jpeg").split(",")[1] ?? "";
  });
  const input = page.locator('input[type="file"]');
  await input.setInputFiles({
    name: "a.png",
    mimeType: "image/png",
    buffer: Buffer.from("no picture"),
  });
  await expect(page.getByRole("alert")).toContainText("Only PNG");
  await input.setInputFiles({
    name: "Beach.jpg",
    mimeType: "image/jpeg",
    buffer: Buffer.from(photo, "base64"),
  });
  await expect(page.getByText("was made smaller")).toBeVisible();
  expect(await sizeOf(page)).toBe("4096x82");
  await expect(page).toHaveTitle("Beach");
  const started = page.waitForEvent("download");
  await button(page, "Download").click();
  expect((await started).suggestedFilename()).toBe("Beach.png");
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 375, height: 667 }, hasTouch: true });

  test("fingers draw, and two of them zoom", async ({ page }) => {
    await button(page, "Conversations").click();
    await create(page);
    for (const name of ["Move", "Adjust colors"]) {
      await expect(tool(page, name)).toBeInViewport({ ratio: 1 });
    }
    await expect(button(page, "Send to chat")).toBeInViewport({ ratio: 1 });
    const width = await page.evaluate(
      () => document.documentElement.scrollWidth,
    );
    expect(width).toBe(375);
    await color(page, "#ff0000");
    const box = await canvas(page).boundingBox();
    if (!box) {
      throw new Error("no picture");
    }
    const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    await page.touchscreen.tap(x, y);
    expect(await pixel(page, 100, 50)).toEqual([255, 0, 0, 255]);

    const session = await page.context().newCDPSession(page);
    const touch = (type: string, ...points: [number, number][]) =>
      session.send("Input.dispatchTouchEvent", {
        type: type as "touchStart",
        touchPoints: points.map(([x, y], id) => ({ x, y, id })),
      });
    await touch("touchStart", [x - 60, y]);
    await touch("touchStart", [x - 60, y], [x + 20, y]);
    await touch("touchMove", [x - 100, y], [x + 60, y]);
    await touch("touchEnd");
    const after = await canvas(page).boundingBox();
    expect(after?.width).toBeGreaterThan(box.width * 1.5);
    // The first finger has left nothing.
    expect(await pixel(page, 35, 50)).toEqual([255, 255, 255, 255]);
    await button(page, "Undo").click();
    expect(await pixel(page, 100, 50)).toEqual([255, 255, 255, 255]);
  });
});
