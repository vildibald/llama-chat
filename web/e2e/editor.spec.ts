import type { Page } from "@playwright/test";

import { answers, expect, say, test } from "./setup.ts";

const tool = (page: Page, name: string) =>
  page
    .getByRole("toolbar", { name: "Tools" })
    .getByRole("button", { name, exact: true });
const button = (page: Page, name: string) =>
  page.getByRole("button", { name, exact: true });
/** Without the mark and the result of a model, which lie above it. */
const canvas = (page: Page) => page.locator("canvas").first();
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
  await button(page, "Create a picture").click();
  await page.getByLabel("Size").selectOption("Own size");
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
  await expect(page).toHaveTitle("Picture");
  await button(page, "Save").click();
  await expect(button(page, "Save")).toBeDisabled();
  // There is something on it now, so it gets a name.
  await expect(page).toHaveTitle("Seen by alpha");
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
    .getByRole("link", { name: "Seen by alpha", exact: true })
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
  await button(page, "Rename Seen by alpha").click();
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
  await expect(page).toHaveTitle("Seen by alpha");
  const started = page.waitForEvent("download");
  await button(page, "Download").click();
  expect((await started).suggestedFilename()).toBe("Seen by alpha.png");
});

/** All pixels outside of a rectangle. */
const outside = (page: Page, rect: [number, number, number, number]) =>
  canvas(page).evaluate((element: HTMLCanvasElement, [x, y, right, bottom]) => {
    const { width, height } = element;
    const all = element.getContext("2d")?.getImageData(0, 0, width, height);
    return [...(all?.data ?? [])]
      .filter((_, index) => {
        const at = Math.floor(index / 4);
        const [px, py] = [at % width, Math.floor(at / width)];
        return px < x || px >= right || py < y || py >= bottom;
      })
      .join();
  }, rect);
/** What the stand-in makes. */
const BLUE = [36, 89, 143, 255];
const GREEN = [20, 150, 60, 255];

test("a model changes only what is marked", async ({ page }) => {
  await create(page);
  await color(page, "#ff0000");
  await drag(page, [10, 20], [190, 20]);
  await tool(page, "Change with a model").click();
  await expect(page.getByText("the whole picture changes")).toBeVisible();
  await expect(button(page, "Go")).toBeDisabled();
  await page.getByRole("slider", { name: /^Size/ }).fill("0.5");
  await drag(page, [100, 60], [110, 60]);
  await expect(button(page, "Go")).toBeDisabled();
  await page.getByLabel("What to change").fill("A blue ball");
  const before = await outside(page, [60, 20, 150, 100]);

  await button(page, "Go").click();
  // The picture itself is not changed yet, and cannot be meanwhile.
  await expect(button(page, "Keep")).toBeVisible();
  await expect(tool(page, "Brush")).toBeDisabled();
  expect(await pixel(page, 105, 60)).toEqual([255, 255, 255, 255]);
  await drag(page, [50, 50], [100, 50]);
  await expect(page.getByLabel("Before and after")).toHaveValue("0.5");
  const shown = await page
    .locator("canvas")
    .last()
    .evaluate((element: HTMLCanvasElement) => [
      ...(element.getContext("2d")?.getImageData(105, 60, 1, 1).data ?? []),
    ]);
  expect(shown).toEqual(BLUE);
  await button(page, "Discard").click();
  expect(await pixel(page, 105, 60)).toEqual([255, 255, 255, 255]);

  // This one takes a mask, and then the stand-in answers with green.
  await page.getByRole("combobox", { name: "Model" }).selectOption("masker");
  await button(page, "Go").click();
  await button(page, "Keep").click();
  await expect(button(page, "Go")).toBeVisible();
  expect(await pixel(page, 105, 60)).toEqual(GREEN);
  expect(await outside(page, [60, 20, 150, 100])).toBe(before);
  // It is saved.
  await expect(button(page, "Save")).toBeDisabled();
  await button(page, "Versions").click();
  const versions = page.getByRole("list", { name: "Versions" });
  await expect(versions.getByRole("listitem")).toHaveCount(2);
  await page.keyboard.press("Escape");
  await button(page, "Undo").click();
  expect(await pixel(page, 105, 60)).toEqual([255, 255, 255, 255]);
});

test("leaving waits until a picture is saved", async ({ page }) => {
  await create(page);
  await drag(page, [40, 50], [60, 50]);
  await page.route("**/versions", async (route) => {
    await new Promise((resolve) => setTimeout(resolve, 500));
    await route.continue();
  });
  await button(page, "Save").click();
  await page.getByRole("link", { name: "New picture" }).click();
  await expect(page.getByText("Edit a picture")).toBeVisible();
  await pictures(page)
    .getByRole("link", { name: "Seen by alpha", exact: true })
    .click();
  await button(page, "Versions").click();
  const versions = page.getByRole("list", { name: "Versions" });
  await expect(versions.getByRole("listitem")).toHaveCount(2);
});

test("a model changes the whole picture, fails or is cancelled", async ({
  page,
}) => {
  await create(page);
  await page.keyboard.press("m");
  await page.getByLabel("What to change").fill("fail");
  await button(page, "Go").click();
  await expect(page.getByRole("alert")).toContainText("out of memory");

  await page.getByLabel("What to change").fill("slow");
  await button(page, "Go").click();
  await expect(page.getByText("The model is working…")).toBeVisible();
  // One is over the picture.
  await expect(page.locator(".wheel")).toHaveCount(2);
  await expect(page.getByRole("alert")).toHaveCount(0);
  await button(page, "Cancel").click();
  await expect(page.locator(".wheel")).toHaveCount(0);
  await expect(button(page, "Go")).toBeEnabled();
  await expect(page.getByRole("alert")).toHaveCount(0);

  await page.getByLabel("What to change").fill("blue");
  await button(page, "Go").click();
  await expect(button(page, "Keep")).toBeVisible();
  // It is not lost without a question.
  await page.getByRole("link", { name: "New picture" }).click();
  await page
    .getByRole("dialog", { name: "Save the changes?" })
    .getByRole("button", { name: "Cancel" })
    .click();
  await button(page, "Keep").click();
  await expect(button(page, "Go")).toBeVisible();
  expect(await sizeOf(page)).toBe("200x100");
  expect(await pixel(page, 5, 5)).toEqual(BLUE);

  // An upscaler needs no text and decides about the size.
  await page.getByRole("combobox", { name: "Model" }).selectOption("upscaler");
  await page.getByLabel("What to change").fill("");
  await button(page, "Go").click();
  await button(page, "Keep").click();
  await expect(button(page, "Go")).toBeVisible();
  expect(await sizeOf(page)).toBe("8x8");
});

test("a new picture can begin with a description", async ({ page }) => {
  await page.getByRole("link", { name: "Editor" }).click();
  await button(page, "Create a picture").click();
  const dialog = page.getByRole("dialog", { name: "Create a picture" });
  await expect(dialog.getByRole("button", { name: "Create" })).toBeVisible();
  await expect(dialog.getByLabel("Model")).toHaveCount(0);
  await dialog.getByLabel("Description").fill("slow");
  await dialog.getByRole("button", { name: "Generate" }).click();
  await expect(dialog.getByText("The model is working…")).toBeVisible();
  await expect(dialog.locator(".wheel")).toBeVisible();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toBeHidden();

  await button(page, "Create a picture").click();
  await dialog.getByLabel("Description").fill("fail");
  await dialog.getByRole("button", { name: "Generate" }).click();
  await expect(dialog.getByRole("alert")).toContainText("out of memory");
  await dialog.getByLabel("Description").fill("A blue sky above the sea");
  await dialog.getByLabel("Size").selectOption("1216x832");
  await dialog.getByRole("button", { name: "Generate" }).click();
  await expect(page).toHaveURL(/\/editor\/\w+$/);
  await expect(page).toHaveTitle("A blue sky above the sea");
  expect(await sizeOf(page)).toBe("1216x832");
  expect(await pixel(page, 600, 400)).toEqual(BLUE);
  await expect(button(page, "Save")).toBeDisabled();

  await page.getByRole("link", { name: "New picture" }).click();
  await button(page, "Create a picture").click();
  await dialog.getByLabel("Description").fill("Two foxes in a forest");
  await dialog.getByRole("button", { name: "Generate" }).click();
  await expect(page).toHaveTitle("Clever foxes");
  await expect(
    pictures(page).getByRole("link", { name: "Clever foxes" }),
  ).toBeVisible();
});

test("explains its buttons", async ({ page }) => {
  const hint = page.getByRole("tooltip");
  /** Those that say nothing about themselves. The one for the sidebar is only on phones. */
  const silent = () =>
    page
      .getByRole("main")
      .locator("button:not([data-hint]):not(.menu)")
      .evaluateAll((all) => all.map((node) => node.outerHTML));
  await page.getByRole("link", { name: "Editor" }).click();
  await button(page, "Open a picture").hover();
  await expect(hint).toContainText("PNG, JPEG or WebP");
  expect(await silent()).toEqual([]);

  await create(page);
  const names = await page
    .getByRole("toolbar", { name: "Tools" })
    .getByRole("button")
    .evaluateAll((all) => all.map((node) => node.ariaLabel ?? ""));
  expect(names).toHaveLength(14);
  for (const name of names) {
    await tool(page, name).click();
    await expect(hint).toBeHidden();
    expect(await silent()).toEqual([]);
  }
  await tool(page, "Change with a model").hover();
  await expect(hint).toContainText("Change with a model M Mark a part");
  await expect(tool(page, "Change with a model")).toHaveAccessibleDescription(
    /Mark a part/,
  );
  // It covers neither the tools nor what is under the mouse.
  const [box, tools] = await Promise.all([
    hint.boundingBox(),
    page.getByRole("toolbar", { name: "Tools" }).boundingBox(),
  ]);
  expect(box?.x).toBeGreaterThanOrEqual((tools?.x ?? 0) + (tools?.width ?? 0));

  // Also why something cannot be pressed yet.
  await expect(button(page, "Undo")).toBeDisabled();
  await button(page, "Undo").hover({ force: true });
  await expect(hint).toContainText("Takes back the last step");
  await page.mouse.move(600, 400);
  await expect(hint).toBeHidden();

  // And for the keyboard.
  await button(page, "Zoom out").focus();
  await page.keyboard.press("Tab");
  await expect(button(page, "Zoom in")).toBeFocused();
  await expect(hint).toContainText("Shows the picture larger");
  await page.keyboard.press("Escape");
  await expect(hint).toBeHidden();
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 375, height: 667 }, hasTouch: true });

  test("fingers draw, and two of them zoom", async ({ page }) => {
    await button(page, "Conversations").click();
    await create(page);
    for (const name of ["Move", "Change with a model", "Adjust colors"]) {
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
