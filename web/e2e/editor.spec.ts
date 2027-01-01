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
  // The picture gets its place only after the first frame.
  await canvas(page).evaluate(async (element) => {
    const place = (): string => JSON.stringify(element.getBoundingClientRect());
    const frame = () => new Promise((done) => requestAnimationFrame(done));
    let before = "";
    while (before !== place()) {
      before = place();
      await frame();
      await frame();
    }
  });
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

test("draws shapes, and blurs", async ({ page }) => {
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

  await tool(page, "Blur").click();
  await page.getByLabel("Strength").fill("32");
  await drag(page, [10, 10], [60, 40]);
  const [red = 0, , blue] = await pixel(page, 48, 38);
  expect(red).toBeGreaterThan(20);
  expect(red).toBeLessThan(235);
  expect(blue).toBe(255);
});

const field = (page: Page) => page.getByLabel("Text on the picture");
/** The rectangle around all pixels of the color, and their number. */
const green = (page: Page) =>
  canvas(page).evaluate((element: HTMLCanvasElement) => {
    const { width, height } = element;
    const all = element.getContext("2d")?.getImageData(0, 0, width, height);
    const found = { count: 0, left: width, top: height, right: 0, bottom: 0 };
    all?.data.forEach((red, at, data) => {
      if (at % 4 === 0 && red < 60 && (data[at + 1] ?? 0) > 200) {
        const [x, y] = [(at / 4) % width, Math.floor(at / 4 / width)];
        found.count++;
        found.left = Math.min(found.left, x);
        found.top = Math.min(found.top, y);
        found.right = Math.max(found.right, x);
        found.bottom = Math.max(found.bottom, y);
      }
    });
    return found;
  });

/** Letters of 20 pixels, from the left and around the height of the click. */
async function write(page: Page, text: string, at: [number, number]) {
  await tool(page, "Text").click();
  await color(page, "#00ff00");
  await page
    .getByRole("slider", { name: /^Size/ })
    .fill(String(Math.log(20) / Math.log(800)));
  await drag(page, at);
  await expect(field(page)).toBeFocused();
  await page.keyboard.type(text);
}

test("types on the picture, and changes it there", async ({ page }) => {
  await create(page);
  await write(page, "██", [20, 30]);
  // The field shows it, so the picture does not yet. Letters choose no tools.
  expect((await green(page)).count).toBe(0);
  await page.keyboard.press("Enter");
  await page.keyboard.type("be");
  await expect(tool(page, "Text")).toHaveAttribute("aria-pressed", "true");
  await page.keyboard.press("Escape");
  await expect(field(page)).toHaveCount(0);
  const first = await green(page);
  expect(first.left).toBeGreaterThanOrEqual(18);
  expect(first.left).toBeLessThan(24);
  expect(first.bottom).toBeGreaterThan(50);

  // It is selected. A click opens it, and one beside it only ends that.
  await drag(page, [25, 30]);
  await expect(field(page)).toHaveValue("██\nbe");
  await page.keyboard.press("Control+a");
  await page.keyboard.type("██");
  await drag(page, [150, 80]);
  await expect(field(page)).toHaveCount(0);
  const second = await green(page);
  expect(second.bottom).toBeLessThan(50);

  await drag(page, [25, 30], [75, 50]);
  const moved = await green(page);
  expect(moved.left).toBe(second.left + 50);
  expect(moved.top).toBe(second.top + 20);
  await expect(field(page)).toHaveCount(0);

  // The corner makes it larger, and so does the panel.
  await drag(page, [moved.right + 1, 62], [moved.right + 40, 85]);
  const larger = await green(page);
  expect(larger.right).toBeGreaterThan(moved.right + 20);
  await expect(page.getByText("20 px")).toHaveCount(0);
  await color(page, "#0000ff");
  expect((await green(page)).count).toBe(0);
  await button(page, "Undo").click();
  expect(await green(page)).toEqual(larger);
  await expect(page.getByLabel("Color code")).toHaveValue("#00ff00");
  await button(page, "Undo").click();
  expect(await green(page)).toEqual(moved);
  await button(page, "Undo").click();
  await button(page, "Undo").click();
  expect(await green(page)).toEqual(first);
  await button(page, "Undo").click();
  expect((await green(page)).count).toBe(0);
  await expect(button(page, "Undo")).toBeDisabled();
  await button(page, "Redo").click();
  expect(await green(page)).toEqual(first);

  // It is selected again.
  await page.keyboard.press("Delete");
  expect((await green(page)).count).toBe(0);
  await button(page, "Undo").click();
  await button(page, "Delete").click();
  expect((await green(page)).count).toBe(0);

  // What is empty was never there.
  await button(page, "Undo").click();
  await page.locator("body").press("Enter");
  await page.keyboard.press("Control+a");
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Escape");
  expect((await green(page)).count).toBe(0);
  await drag(page, [100, 50]);
  await expect(field(page)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(button(page, "Delete")).toHaveCount(0);
});

test("a text can still be changed after saving, until it is opened again", async ({
  page,
}) => {
  await create(page);
  await write(page, "██", [20, 30]);
  // What is being typed counts.
  await expect(button(page, "Undo")).toBeEnabled();
  await button(page, "Save").click();
  await expect(button(page, "Save")).toBeDisabled();
  await chats(page).click();
  await expect(page.getByLabel("Message", { exact: true })).toBeVisible();
  await page.goBack();
  const saved = await green(page);
  expect(saved.count).toBeGreaterThan(100);
  await drag(page, [25, 30], [75, 50]);
  expect((await green(page)).left).toBe(saved.left + 50);
  await button(page, "Undo").click();
  await button(page, "Save").click();
  await expect(button(page, "Save")).toBeDisabled();

  await page.reload();
  await expect.poll(() => green(page)).toEqual(saved);
  await tool(page, "Text").click();
  await drag(page, [25, 30], [75, 50]);
  // There is no text any more, so a new one begins.
  await expect(field(page)).toHaveValue("");
  await page.keyboard.press("Escape");
  expect(await green(page)).toEqual(saved);
});

test("texts go along with the other tools", async ({ page }) => {
  await create(page);
  await write(page, "██", [60, 50]);
  await tool(page, "Crop").click();
  const start = await green(page);
  await drag(page, [40, 20], [140, 70]);
  await button(page, "Crop").last().click();
  const cropped = await green(page);
  expect(cropped).toEqual({
    count: start.count,
    left: start.left - 40,
    right: start.right - 40,
    top: start.top - 20,
    bottom: start.bottom - 20,
  });

  await tool(page, "Resize and turn").click();
  await page.getByLabel("Width").fill("200");
  await button(page, "Resize").click();
  expect((await green(page)).right).toBeGreaterThan(cropped.right * 1.9);
  await tool(page, "Text").click();
  await drag(page, [50, 60]);
  await expect(page.getByText("40 px")).toBeVisible();

  // The picker sees it, and drawing beside it changes nothing about it.
  await tool(page, "Color picker").click();
  await color(page, "#000000");
  await drag(page, [60, 60]);
  await expect(page.getByLabel("Color code")).toHaveValue("#00ff00");
  await tool(page, "Rectangle").click();
  await color(page, "#ff0000");
  await drag(page, [170, 10], [180, 90]);
  await tool(page, "Text").click();
  await drag(page, [50, 60]);
  await expect(button(page, "Delete")).toBeVisible();

  // What is blurred cannot be moved away again, except by undoing.
  const before = await green(page);
  await tool(page, "Blur").click();
  await page.getByLabel("Strength").fill("64");
  await page.getByRole("slider", { name: /^Size/ }).fill("0.8");
  await drag(page, [20, 60], [140, 60]);
  expect((await green(page)).count).toBeLessThan(before.count / 4);
  await tool(page, "Text").click();
  await drag(page, [50, 60]);
  await expect(field(page)).toHaveValue("");
  await page.keyboard.press("Escape");
  await button(page, "Undo").click();
  expect(await green(page)).toEqual(before);
  await drag(page, [50, 60]);
  await expect(button(page, "Delete")).toBeVisible();

  await tool(page, "Resize and turn").click();
  await button(page, "Flip left and right").click();
  const flipped = await green(page);
  expect(flipped.right).toBe(199 - before.left);
  expect(flipped.count).toBe(before.count);
  await button(page, "Undo").click();
  await tool(page, "Text").click();
  await drag(page, [50, 60]);
  await page.keyboard.press("Enter");
  await expect(field(page)).toHaveValue("██");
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
    .getByRole("list", { name: "Attached files" })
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

test("a mark is taken away with Ctrl, or the button of a pen", async ({
  page,
}) => {
  await create(page);
  await page.keyboard.press("m");
  await page.getByRole("slider", { name: /^Size/ }).fill("0.5");
  const marked = (x: number, y: number): Promise<boolean> =>
    page
      .locator("canvas")
      .last()
      .evaluate(
        (element: HTMLCanvasElement, [x, y]) =>
          (element.getContext("2d")?.getImageData(x, y, 1, 1).data[3] ?? 0) > 0,
        [x, y] as const,
      );
  const clear = button(page, "Clear the mark");
  await drag(page, [60, 50], [140, 50]);
  expect(await marked(100, 50)).toBe(true);

  await page.keyboard.down("Control");
  await expect(page.locator(".tip")).toHaveClass(/away/);
  await drag(page, [100, 50], [101, 50]);
  await page.keyboard.up("Control");
  await expect(page.locator(".tip")).not.toHaveClass(/away/);
  expect(await marked(100, 50)).toBe(false);
  expect(await marked(60, 50)).toBe(true);
  // Without it, it marks again.
  await drag(page, [100, 50], [101, 50]);
  expect(await marked(100, 50)).toBe(true);

  const box = await canvas(page).boundingBox();
  const width = await canvas(page).evaluate((c: HTMLCanvasElement) => c.width);
  const session = await page.context().newCDPSession(page);
  const pen = async (
    type: "mouseMoved" | "mousePressed" | "mouseReleased",
    at: number,
    held: "none" | "left" | "right",
    buttons: number,
  ): Promise<void> => {
    const scale = (box?.width ?? 0) / width;
    await session.send("Input.dispatchMouseEvent", {
      type,
      x: (box?.x ?? 0) + at * scale,
      y: (box?.y ?? 0) + 50 * scale,
      button: held,
      buttons,
      clickCount: type === "mouseMoved" ? 0 : 1,
      pointerType: "pen",
    });
  };
  const stroke = async (held: "left" | "right", hovers = 0): Promise<void> => {
    const buttons = held === "left" ? 1 : 2;
    await pen("mouseMoved", 60, "none", hovers);
    await pen("mousePressed", 60, held, buttons);
    await pen("mouseMoved", 61, held, buttons);
    await pen("mouseReleased", 61, held, 0);
  };
  await stroke("right");
  expect(await marked(60, 50)).toBe(false);
  await stroke("left");
  expect(await marked(60, 50)).toBe(true);
  // As with a Samsung pen: a press above the picture switches, and another one switches back.
  const removes = page.getByLabel("Take away from the mark");
  const press = async (): Promise<void> => {
    await pen("mouseMoved", 60, "none", 0);
    await pen("mouseMoved", 61, "none", 1);
    await pen("mouseMoved", 60, "none", 0);
  };
  await press();
  await expect(removes).toBeChecked();
  await expect(page.locator(".tip")).toHaveClass(/away/);
  await stroke("left");
  expect(await marked(60, 50)).toBe(false);
  await press();
  await expect(removes).not.toBeChecked();
  await stroke("left");
  expect(await marked(60, 50)).toBe(true);
  // Where it can draw with the button held, letting go switches back.
  await stroke("left", 1);
  expect(await marked(60, 50)).toBe(false);
  await pen("mouseMoved", 60, "none", 0);
  await expect(removes).not.toBeChecked();
  await expect(clear).toBeEnabled();

  // A brush does not care.
  await tool(page, "Brush").click();
  await stroke("right");
  expect(await pixel(page, 60, 50)).toEqual([255, 255, 255, 255]);
});

test("the magic eraser lets a model fill what is marked", async ({ page }) => {
  await create(page);
  await color(page, "#ff0000");
  await drag(page, [90, 50], [120, 50]);
  await page.keyboard.press("x");
  await expect(tool(page, "Magic eraser")).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  const erase = button(page, "Erase");
  await expect(erase).toBeDisabled();
  await page.getByRole("slider", { name: /^Size/ }).fill("0.5");
  await drag(page, [100, 50], [110, 50]);
  const mark = (): Promise<number[]> =>
    page
      .locator("canvas")
      .last()
      .evaluate((element: HTMLCanvasElement) => [
        ...(element.getContext("2d")?.getImageData(105, 50, 1, 1).data ?? []),
      ]);
  const [red = 0] = await mark();
  expect(red).toBeGreaterThan(250);
  // The other tool has the same mark, in its own color, but not the same text.
  await page.getByLabel("Anything else?").fill("It is all white.");
  await tool(page, "Change with a model").click();
  const [lessRed = 255] = await mark();
  expect(lessRed).toBeLessThan(180);
  await expect(page.getByLabel("What to change")).toHaveValue("");
  await tool(page, "Magic eraser").click();
  await expect(
    page.getByRole("combobox", { name: "Model" }).locator("option"),
  ).toHaveText(["painter", "masker"]);

  const before = await outside(page, [60, 10, 150, 90]);
  // Playwright does not show forms with files.
  await page.evaluate(() => {
    const original = window.fetch;
    window.fetch = (input, init) => {
      if (init?.body instanceof FormData) {
        Object.assign(window, { sent: init.body });
      }
      return original(input, init);
    };
  });
  await erase.click();
  await expect(button(page, "Keep")).toBeVisible();
  const sent = await page.evaluate(async () => {
    const { sent } = window as unknown as { sent: FormData };
    const order = sent.get("order");
    const picture = await createImageBitmap(sent.get("picture") as Blob);
    const { width, height } = picture;
    const context = new OffscreenCanvas(width, height).getContext("2d");
    context?.drawImage(picture, 0, 0);
    const at = (x: number, y: number): number[] => [
      ...(context?.getImageData(width * x, height * y, 1, 1).data ?? []),
    ];
    return {
      order: order instanceof Blob ? await order.text() : order,
      hole: at(105 / 200, 0.5),
      corner: at(0.02, 0.02),
    };
  });
  expect(sent.order).toContain("The flat magenta area is a hole");
  expect(sent.order).toContain("else as it is. It is all white.");
  expect(sent.hole).toEqual([255, 0, 255, 255]);
  expect(sent.corner).toEqual([255, 255, 255, 255]);
  await button(page, "Keep").click();
  await expect(erase).toBeDisabled();
  expect(await pixel(page, 105, 50)).toEqual(BLUE);
  expect(await outside(page, [60, 10, 150, 90])).toBe(before);
  await button(page, "Undo").click();
  expect(await pixel(page, 105, 50)).toEqual([255, 0, 0, 255]);

  // A mask goes further than the hole, or its color stays at the edge.
  await page.getByRole("combobox", { name: "Model" }).selectOption("masker");
  await drag(page, [100, 50], [110, 50]);
  await erase.click();
  await expect(button(page, "Keep")).toBeVisible();
  const widths = await page.evaluate(async () => {
    const { sent } = window as unknown as { sent: FormData };
    const count = async (
      name: string,
      isMarked: (pixel: Uint8ClampedArray) => boolean,
    ): Promise<number> => {
      const picture = await createImageBitmap(sent.get(name) as Blob);
      const { width, height } = picture;
      const context = new OffscreenCanvas(width, height).getContext("2d");
      context?.drawImage(picture, 0, 0);
      const row = context?.getImageData(0, height / 2, width, 1).data;
      return [...Array(width).keys()].filter(
        (x) => row && isMarked(row.slice(x * 4, x * 4 + 4)),
      ).length;
    };
    return {
      hole: await count("picture", ([, green = 255]) => green < 128),
      mask: await count("mask", ([, , , alpha = 255]) => alpha < 255),
    };
  });
  expect(widths.hole).toBeGreaterThan(0);
  expect(widths.mask).toBeGreaterThan(widths.hole + 2 * 32);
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
  expect(names).toHaveLength(15);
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
    for (const name of [
      "Move",
      "Change with a model",
      "Magic eraser",
      "Adjust colors",
    ]) {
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

  test("a tap opens the keyboard, and the text stays in sight", async ({
    page,
  }) => {
    await button(page, "Conversations").click();
    await create(page);
    await tool(page, "Text").click();
    await color(page, "#00ff00");
    const box = await canvas(page).boundingBox();
    if (!box) {
      throw new Error("no picture");
    }
    await page.touchscreen.tap(box.x + 30, box.y + box.height - 10);
    await expect(field(page)).toBeFocused();
    // The tools make room for the keyboard, which makes the page smaller.
    await expect(tool(page, "Text")).toBeHidden();
    await page.setViewportSize({ width: 375, height: 300 });
    await page.keyboard.type("A long text\nwith two lines");
    const screen = page.getByRole("application", { name: "Picture" });
    const inside = async (): Promise<boolean> => {
      const [text, around] = await Promise.all([
        field(page).boundingBox(),
        screen.boundingBox(),
      ]);
      return (
        !!text &&
        !!around &&
        text.y + text.height / 2 > around.y &&
        text.y + text.height / 2 < around.y + around.height
      );
    };
    await expect.poll(inside).toBe(true);
    await page.setViewportSize({ width: 375, height: 667 });
    await expect(field(page)).toHaveValue("A long text\nwith two lines");
    await page.touchscreen.tap(200, 100);
    await expect(field(page)).toHaveCount(0);
    await expect(tool(page, "Text")).toBeVisible();
    await expect(button(page, "Delete")).toBeVisible();
    // Everything is where it was.
    await expect.poll(() => canvas(page).boundingBox()).not.toBeNull();
    expect((await green(page)).count).toBeGreaterThan(50);
  });
});
