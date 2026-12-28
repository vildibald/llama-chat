import { expect, test as base, type Page } from "@playwright/test";

/** Logged in as a user that no other test has. */
const test = base.extend<{ user: string }>({
  user: [
    async ({ page }, use, info) => {
      const user = `u-${info.testId}-${info.retry}`;
      await page.goto("/");
      await page.getByLabel("Username").fill(user);
      await page.getByLabel("Password").fill("right");
      await page.getByRole("button", { name: "Log in" }).click();
      await expect(page.getByLabel("Message", { exact: true })).toBeVisible();
      await use(user);
    },
    { auto: true },
  ],
});

const answers = (page: Page) => page.getByRole("article", { name: "Answer" });
const list = (page: Page) =>
  page.getByRole("navigation", { name: "Conversations" });
const stop = (page: Page) => page.getByRole("button", { name: "Stop" });

async function say(page: Page, text: string): Promise<void> {
  await page.getByLabel("Message", { exact: true }).fill(text);
  await page.keyboard.press("Enter");
}

test("a conversation from login to logout", async ({ page, user }) => {
  const bodies: Promise<string>[] = [];
  const urls: string[] = [];
  page.on("response", (response) => {
    urls.push(response.url());
    bodies.push(response.text().catch(() => ""));
  });
  await expect(page.getByLabel("Model").getByRole("option")).toHaveText([
    "alpha",
    "beta",
  ]);
  await say(page, "Hello\nthere");
  await expect(answers(page)).toContainText("alpha read 1: Hello");
  await expect(page).toHaveURL(/\/c\/\w+$/);
  await expect(page).toHaveTitle("Hello");
  await expect(page.getByText("Let me see.")).toBeHidden();
  await page.getByText("Reasoning").click();
  await expect(page.getByText("Let me see.")).toBeVisible();

  await page.reload();
  await expect(answers(page)).toContainText("alpha read 1: Hello");
  await expect(list(page).getByRole("link", { name: "Hello" })).toBeVisible();
  await page.getByLabel("Model").selectOption("beta");
  await say(page, "And now?");
  await expect(answers(page).last()).toContainText("beta read 3: And now?");

  // The last choice counts for new conversations.
  await list(page).getByRole("link", { name: "New chat" }).click();
  await expect(page).toHaveURL("/");
  await expect(answers(page)).toHaveCount(0);
  await expect(page.getByLabel("Model")).toHaveValue("beta");
  await page.goBack();
  await expect(answers(page)).toHaveCount(2);

  await expect(list(page)).toContainText(user);
  await page.getByRole("button", { name: "Log out" }).click();
  await expect(page.getByLabel("Username")).toBeVisible();
  const text = (await Promise.all(bodies)).join("\n") + urls.join("\n");
  expect(text).toContain("alpha");
  expect(text).not.toMatch(/sk-llb|llb-token|18080/);
});

test("stops an answer and goes on", async ({ page }) => {
  await say(page, "slow story");
  await expect(answers(page)).toContainText("word5");
  await stop(page).click();
  await expect(stop(page)).toBeHidden();
  const kept = await answers(page).innerText();
  await say(page, "Go on");
  await expect(answers(page).last()).toContainText("read 3: Go on");
  expect(await answers(page).first().innerText()).toContain("word5");
  expect(kept).not.toContain("word299");
  await page.reload();
  await expect(answers(page).first()).toContainText("word5");
});

test("follows the text until the user scrolls up", async ({ page }) => {
  const toEnd = () =>
    page.locator(".scroller").evaluate((node) => {
      return node.scrollHeight - node.scrollTop - node.clientHeight;
    });
  await say(page, "slow story");
  for (const word of ["word30", "word45", "word60"]) {
    await expect(answers(page)).toContainText(word);
    expect(await toEnd()).toBeLessThan(100);
  }
  await page.mouse.move(700, 300);
  await page.mouse.wheel(0, -5000);
  await expect(answers(page)).toContainText("word90");
  const first = answers(page).getByText("word0", { exact: true });
  await expect(first).toBeInViewport();
  await page.mouse.wheel(0, 50_000);
  await expect.poll(toEnd).toBeLessThan(100);
  await expect(answers(page)).toContainText("word120");
  expect(await toEnd()).toBeLessThan(100);
  await stop(page).click();
});

test("answers again", async ({ page }) => {
  await say(page, "Hi");
  await expect(answers(page)).toContainText("time 1");
  await page.getByRole("button", { name: "Copy" }).click();
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  expect(copied).toBe("alpha read 1: Hi, time 1");
  await page.getByRole("button", { name: "Answer again" }).click();
  await expect(answers(page)).toContainText("read 1: Hi, time 2");
  await page.reload();
  await expect(answers(page)).toHaveCount(1);
  await expect(answers(page)).toContainText("time 2");
});

test("shows an error and tries again", async ({ page }) => {
  await say(page, "fail please");
  await expect(page.getByRole("alert")).toContainText("out of memory");
  await page.reload();
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(answers(page)).toContainText("read 1: fail please, time 2");
  await expect(page.getByRole("button", { name: "Try again" })).toBeHidden();
  await say(page, "cut it");
  await expect(page.getByText("limit for its length")).toBeVisible();
});

test("gives a message back that was not sent", async ({ page }) => {
  await say(page, "One");
  await expect(answers(page)).toContainText("One");
  await page.route("**/messages", (route) => route.abort());
  await say(page, "Two");
  await expect(page.getByRole("alert")).toBeVisible();
  await expect(page.getByLabel("Message", { exact: true })).toHaveValue("Two");
  await expect(page.getByRole("article")).toHaveCount(2);
});

test("renames and deletes conversations", async ({ page }) => {
  await say(page, "First");
  await expect(answers(page)).toContainText("First");
  await list(page).getByRole("link", { name: "New chat" }).click();
  await say(page, "Second");
  await expect(answers(page)).toContainText("Second");
  await list(page).getByRole("link", { name: "First" }).hover();
  await list(page).getByRole("button", { name: "Rename First" }).click();
  await page.getByLabel("Title").fill("Better");
  await page.keyboard.press("Enter");
  const better = list(page).getByRole("link", { name: "Better" });
  await expect(better).toBeVisible();

  await list(page).getByRole("button", { name: "Delete Second" }).click();
  await page.getByRole("button", { name: "Cancel" }).click();
  await list(page).getByRole("button", { name: "Delete Second" }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page).toHaveURL("/");
  await page.reload();
  await expect(list(page).getByRole("listitem")).toHaveCount(1);
  await expect(better).toBeVisible();
});

test("answers two conversations at once", async ({ page }) => {
  await say(page, "slow one");
  await expect(answers(page)).toContainText("word5");
  await list(page).getByRole("link", { name: "New chat" }).click();
  const mark = list(page).getByRole("img", { name: "Is being answered" });
  await expect(mark).toBeVisible();
  await say(page, "Quick");
  await expect(answers(page)).toContainText("Quick");
  await list(page).getByRole("link", { name: "slow one" }).click();
  await expect(answers(page)).toContainText("word60");

  // Leaving the page would stop the answer.
  page.once("dialog", (dialog) => void dialog.dismiss());
  const asked = page.waitForEvent("dialog");
  await page.close({ runBeforeUnload: true });
  expect((await asked).type()).toBe("beforeunload");
  await stop(page).click();
  await expect(mark).toBeHidden();
});

test("shows Markdown and nothing dangerous", async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 400 });
  const elsewhere: string[] = [];
  const violations: string[] = [];
  page.on("request", (request) => {
    if (!request.url().startsWith("http://localhost:18070/")) {
      elsewhere.push(request.url());
    }
  });
  page.on("console", (message) => {
    if (message.type() === "error") {
      violations.push(message.text());
    }
  });
  await say(page, "markdown");
  const answer = answers(page);
  await expect(answer.getByRole("heading", { name: "Title" })).toBeVisible();
  // It follows also when a lot of text comes at once.
  await expect(
    page.getByRole("button", { name: "Answer again" }),
  ).toBeInViewport();
  await expect(answer.getByRole("cell", { name: "3" })).toHaveClass("right");
  await expect(answer.locator(".hljs-number")).toHaveText("42");
  await answer.locator(".code").getByRole("button", { name: "Copy" }).click();
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  expect(copied).toBe("const answer = 42;\n");

  await expect(answer.getByRole("link", { name: "pixel" })).toBeVisible();
  await expect(answer.locator("img, script")).toHaveCount(0);
  await expect(answer.getByRole("link", { name: "bad" })).toHaveCount(0);
  await expect(page).toHaveTitle("markdown");
  expect(elsewhere).toEqual([]);
  expect(violations).toEqual([]);
});

test("runs tools and shows what they return", async ({ page }) => {
  await say(page, "use draw report fail");
  const answer = answers(page);
  // The model gets the text of the last one.
  await expect(answer).toContainText("no paper, time");
  const check = async (): Promise<void> => {
    const picture = answer.getByRole("img", { name: "picture-1.png" });
    await expect(picture).toBeVisible();
    const width = picture.evaluate((img: HTMLImageElement) => img.naturalWidth);
    expect(await width).toBe(1);
    await expect(
      answer.locator("details", { hasText: "docs › fail" }),
    ).toContainText("failed");
    await expect(
      answer.locator("details", { hasText: "docs › draw" }),
    ).toContainText("done");
  };
  await check();
  await page.reload();
  await check();

  await answer.getByText("docs › draw").click();
  await expect(answer).toContainText('"a": 1');
  await expect(answer).toContainText("You cannot see it.");

  const link = answer.getByRole("link", { name: /My report\.html 1 kB/ });
  const started = page.waitForEvent("download");
  await link.click();
  expect((await started).suggestedFilename()).toBe("My report.html");
  // Also without `download`, it does not run as a page.
  const response = await page.request.get(
    (await link.getAttribute("href")) ?? "",
  );
  expect(response.headers()["content-type"]).toBe("application/octet-stream");
});

test("switches tools off", async ({ page }) => {
  const button = page.getByRole("button", { name: /^Tools/ });
  const tools = page.getByRole("group", { name: "Tools" });
  const toggle = (name: string) => tools.getByRole("checkbox", { name });
  await expect(button).toHaveAccessibleName("Tools, 3 on");
  await button.click();
  await expect(tools).toContainText("gone not reachable");
  await toggle("draw").uncheck();
  await page.keyboard.press("Escape");
  await expect(tools).toBeHidden();
  await say(page, "tools");
  await expect(answers(page)).toContainText("has docs__report docs__fail.");

  await page.reload();
  await expect(button).toHaveAccessibleName("Tools, 2 on");
  await button.click();
  await toggle("docs").uncheck();
  await expect(toggle("report")).toBeDisabled();
  await page.getByLabel("Message", { exact: true }).click();
  await expect(tools).toBeHidden();
  await say(page, "tools");
  await expect(answers(page).last()).toContainText("has nothing.");
  // A new conversation has all of them.
  await list(page).getByRole("link", { name: "New chat" }).click();
  await expect(button).toHaveAccessibleName("Tools, 3 on");
});

test("a lost session leads to the login", async ({ page, context }) => {
  await say(page, "Hi");
  await expect(answers(page)).toContainText("Hi");
  await context.clearCookies();
  await say(page, "Again");
  await expect(page.getByLabel("Username")).toBeVisible();
  await expect(page.getByRole("alert")).toContainText("session has ended");
});

test("a conversation that does not exist", async ({ page }) => {
  await page.goto("/c/nope");
  await expect(page.getByRole("alert")).toContainText("not exist");
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 375, height: 667 }, hasTouch: true });

  test("the list lies over the conversation", async ({ page }) => {
    // A title and code that are wider than the screen.
    await say(page, "markdown ".repeat(12));
    await expect(answers(page)).toContainText("markdown");
    const send = page.getByRole("button", { name: "Send" });
    await expect(send).toBeInViewport({ ratio: 1 });
    await expect(page.getByRole("article").first()).toBeInViewport({
      ratio: 1,
    });
    await page.getByRole("button", { name: /^Tools/ }).click();
    const tools = page.getByRole("group", { name: "Tools" });
    await expect(tools).toBeInViewport({ ratio: 1 });
    await expect(list(page)).toBeHidden();
    await page.getByRole("button", { name: "Conversations" }).click();
    await list(page).getByRole("link", { name: "New chat" }).click();
    await expect(list(page)).toBeHidden();
    await expect(answers(page)).toHaveCount(0);
    const width = await page.evaluate(
      () => document.documentElement.scrollWidth,
    );
    expect(width).toBe(375);
  });
});
