import { readFile } from "node:fs/promises";

import { answers, expect, list, openModels, say, stop, test } from "./setup.ts";

test("a conversation from login to logout", async ({ page, user }) => {
  const bodies: Promise<string>[] = [];
  const urls: string[] = [];
  page.on("response", (response) => {
    urls.push(response.url());
    bodies.push(response.text().catch(() => ""));
  });
  const names = (await openModels(page)).chat.locator("label");
  await expect(names).toHaveText(["alpha", "beta"]);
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
  const models = page.getByRole("button", { name: "Models, " });
  await expect(models).toHaveAccessibleName("Models, alpha");
  await (await openModels(page)).chat.getByLabel("beta").check();
  await page.keyboard.press("Escape");
  await expect(names).toHaveCount(0);
  await say(page, "And now?");
  await expect(answers(page).last()).toContainText("beta read 3: And now?");

  // The last choice counts for new conversations.
  await list(page).getByRole("link", { name: "New chat" }).click();
  await expect(page).toHaveURL("/");
  await expect(answers(page)).toHaveCount(0);
  await expect(models).toHaveAccessibleName("Models, beta");
  await page.goBack();
  await expect(answers(page)).toHaveCount(2);

  await expect(list(page)).toContainText(user);
  await page.getByRole("button", { name: "Log out" }).click();
  await expect(page.getByLabel("Username")).toBeVisible();
  const text = (await Promise.all(bodies)).join("\n") + urls.join("\n");
  expect(text).toContain("alpha");
  expect(text).not.toMatch(/sk-llb|llb-token|18080/);
});

test("the user chooses how much the model thinks", async ({ page }) => {
  const { chat, effort } = await openModels(page);
  // Alpha has nothing to choose.
  await expect(effort).toHaveCount(0);
  await chat.getByLabel("beta").check();
  await expect(effort.locator("label")).toHaveText([
    /Automatic\s*high/,
    "none",
    "low",
    "high",
  ]);
  await expect(effort.getByLabel("Automatic")).toBeChecked();
  await say(page, "effort");
  await expect(answers(page)).toContainText("effort high");
  await expect(stop(page)).toBeHidden();

  const saved = page.waitForResponse(
    (response) => response.request().method() === "PATCH",
  );
  await openModels(page);
  await effort.getByLabel("low").check();
  expect((await saved).status()).toBe(200);
  const models = page.getByRole("button", { name: "Models, " });
  await expect(models).toHaveAccessibleName("Models, beta, effort low");
  await page.reload();
  await expect(models).toHaveAccessibleName("Models, beta, effort low");
  await say(page, "effort");
  await expect(answers(page).last()).toContainText("effort low");
  await expect(stop(page)).toBeHidden();

  // The choice waits while the conversation has a model without it.
  await openModels(page);
  await chat.getByLabel("alpha").check();
  await expect(models).toHaveAccessibleName("Models, alpha");
  await say(page, "effort");
  await expect(answers(page).last()).toContainText("effort unset");
  await expect(stop(page)).toBeHidden();
  await openModels(page);
  await chat.getByLabel("beta").check();
  await expect(effort.getByLabel("low")).toBeChecked();

  // New conversations begin with the last choice.
  await page.getByRole("link", { name: "New chat" }).click();
  await expect(models).toHaveAccessibleName("Models, beta, effort low");
  await say(page, "effort");
  await expect(answers(page)).toContainText("effort low");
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

test("the model gives a conversation its title", async ({ page }) => {
  await say(page, "Tell me about foxes");
  const named = list(page).getByRole("link", { name: "Clever foxes" });
  await expect(named).toBeVisible();
  await expect(page).toHaveTitle("Clever foxes");
  await page.reload();
  await expect(named).toBeVisible();

  // One of the user stays.
  await named.hover();
  await list(page).getByRole("button", { name: "Rename Clever foxes" }).click();
  await page.getByLabel("Title").fill("Mine");
  await page.keyboard.press("Enter");
  await expect(page).toHaveTitle("Mine");
  const asked = page.waitForResponse(/\/name$/);
  await say(page, "More about foxes");
  await asked;
  await expect(answers(page)).toHaveCount(2);
  await expect(page).toHaveTitle("Mine");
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
  await expect(button).toHaveAccessibleName("Tools, 16 on");
  await button.click();
  await expect(tools).toContainText("gone not reachable");
  await toggle("draw").uncheck();
  await page.keyboard.press("Escape");
  await expect(tools).toBeHidden();
  await say(page, "tools");
  await expect(answers(page)).toContainText(
    "has skills__load docs__report docs__office docs__fail media__make_image media__edit_image media__make_video memory__save memory__delete memory__search memory__read web__search web__read.",
  );

  await page.reload();
  await expect(button).toHaveAccessibleName("Tools, 15 on");
  await button.click();
  await toggle("docs").uncheck();
  await toggle("media").uncheck();
  await toggle("skills").uncheck();
  await toggle("memory").uncheck();
  await toggle("web").uncheck();
  await expect(toggle("fail")).toBeDisabled();
  await page.getByLabel("Message", { exact: true }).click();
  await expect(tools).toBeHidden();
  await say(page, "tools");
  await expect(answers(page).last()).toContainText("has nothing.");
  // A new conversation has all of them.
  await list(page).getByRole("link", { name: "New chat" }).click();
  await expect(button).toHaveAccessibleName("Tools, 16 on");
});

test("the model loads a skill and uses its tool", async ({ page }) => {
  await say(page, "memo");
  const answer = answers(page);
  await expect(answer).toContainText("Skill: memo");
  await expect(answer).toContainText("docs › memo");
  const started = page.waitForEvent("download");
  await answer.getByRole("link", { name: /Tea\.txt/ }).click();
  const path = await (await started).path();
  expect(await readFile(path, "utf8")).toBe("Tea is out.");
  await page.reload();
  await expect(answer).toContainText("Skill: memo");
});

test("pins a skill", async ({ page }) => {
  const button = page.getByRole("button", { name: /^Skills/ });
  const skills = page.getByRole("group", { name: "Skills" });
  const toggle = (name: string) =>
    skills.getByRole("checkbox", { name, exact: true });
  await expect(button).toHaveAccessibleName("Skills, 0 on");
  await say(page, "tools");
  await expect(answers(page)).not.toContainText("docs__memo");
  await button.click();
  // The server docs of the tests has no tool for this one.
  await expect(toggle("xlsx")).toBeDisabled();
  await expect(skills).toContainText("its tools are missing");
  await toggle("memo").check();
  await page.keyboard.press("Escape");
  await expect(skills).toBeHidden();
  await expect(button).toHaveAccessibleName("Skills, 1 on");
  await page.reload();
  await expect(button).toHaveAccessibleName("Skills, 1 on");
  await say(page, "tools");
  await expect(answers(page).last()).toContainText("docs__memo");
  await expect(answers(page).last()).toContainText("Memos are short.");

  await list(page).getByRole("link", { name: "New chat" }).click();
  await expect(button).toHaveAccessibleName("Skills, 0 on");
  // Chosen before there is a conversation.
  await button.click();
  await toggle("memo").check();
  await say(page, "tools");
  await expect(answers(page)).toContainText("Memos are short.");
  await button.click();
  await toggle("memo").uncheck();
  await page.keyboard.press("Escape");
  await say(page, "tools");
  await expect(answers(page)).toHaveCount(2);
  await expect(answers(page).last()).toContainText("has skills__load");
});

test("commands load skills", async ({ page }) => {
  const input = page.getByLabel("Message", { exact: true });
  const commands = page.getByRole("listbox", { name: "Commands" });
  const skills = page.getByRole("button", { name: /^Skills/ });
  await input.pressSequentially("/");
  // The other skills have no tools here.
  await expect(commands.getByRole("option")).toContainText(["/memo"]);
  await expect(commands.getByRole("option", { selected: true })).toContainText(
    "/memo",
  );
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(input).toHaveValue("");
  await expect(commands).toBeHidden();
  await expect(skills).toHaveAccessibleName("Skills, 1 on");
  await page.getByRole("link", { name: "New chat" }).click();
  await expect(skills).toHaveAccessibleName("Skills, 0 on");

  // The skill counts for the first message already.
  await input.fill("/memo tools");
  await expect(input).toHaveValue("tools");
  await expect(skills).toHaveAccessibleName("Skills, 1 on");
  await page.keyboard.press("Enter");
  await expect(answers(page)).toContainText("Memos are short.");

  await input.pressSequentially("/m");
  await expect(commands).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(commands).toBeHidden();
  await expect(input).toHaveValue("/m");
  await say(page, "/etc/hosts is a file");
  await expect(answers(page).last()).toContainText("/etc/hosts is a file");
});

test("a message waits for its skill", async ({ page }) => {
  await say(page, "tools");
  await expect(answers(page)).not.toContainText("Memos are short.");
  const sent: string[] = [];
  let works = false;
  await page.route("**/api/conversations/*", async (route) => {
    await new Promise((resolve) => setTimeout(resolve, 300));
    sent.push("skill");
    await (works ? route.continue() : route.abort());
  });
  page.on("request", (request) => {
    if (request.url().endsWith("/messages")) {
      sent.push("message");
    }
  });
  const input = page.getByLabel("Message", { exact: true });
  await say(page, "/memo tools");
  await expect(page.getByRole("alert")).toBeVisible();
  await expect(input).toHaveValue("tools");
  expect(sent).toEqual(["skill"]);
  works = true;
  await say(page, "/memo tools");
  await expect(answers(page).last()).toContainText("Memos are short.");
  expect(sent).toEqual(["skill", "skill", "message"]);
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

  test("a tap chooses a command", async ({ page }) => {
    const input = page.getByLabel("Message", { exact: true });
    await input.tap();
    await input.pressSequentially("/");
    const command = page.getByRole("option", { name: "/memo" });
    await expect(command).toBeInViewport({ ratio: 1 });
    await command.tap();
    await expect(input).toHaveValue("");
    await expect(input).toBeFocused();
    await expect(
      page.getByRole("button", { name: "Skills, 1 on" }),
    ).toBeVisible();
  });

  test("descriptions of skills can be read to the end", async ({ page }) => {
    await page.getByRole("button", { name: /^Skills/ }).tap();
    const list = page.getByRole("group", { name: "Skills" });
    const descriptions = list.locator(".description");
    await expect(descriptions.first()).toBeVisible();
    for (const text of await descriptions.all()) {
      const isWhole = await text.evaluate(
        (node) => node.scrollHeight <= node.clientHeight,
      );
      expect(isWhole).toBe(true);
    }
    const last = list.getByRole("checkbox").last();
    await last.scrollIntoViewIfNeeded();
    await expect(last).toBeInViewport({ ratio: 1 });
    const [menu, box] = await Promise.all([
      list.boundingBox(),
      page.locator(".box").boundingBox(),
    ]);
    // Without the border of the box.
    expect(menu?.width).toBe((box?.width ?? 0) - 2);
  });

  test("the end stays visible above the keyboard", async ({ page }) => {
    // Browsers in tests have no keyboard, so this asks for the behavior and imitates it.
    await expect(page.locator("meta[name=viewport]")).toHaveAttribute(
      "content",
      /interactive-widget=resizes-content/,
    );
    const toEnd = () =>
      page.locator(".scroller").evaluate((node) => {
        return node.scrollHeight - node.scrollTop - node.clientHeight;
      });
    for (const count of [1, 2, 3]) {
      await say(page, "markdown");
      await expect(answers(page)).toHaveCount(count);
      await expect(stop(page)).toBeHidden();
    }
    await expect.poll(toEnd).toBeLessThan(2);
    const top = () =>
      page.locator(".scroller").evaluate((node) => node.scrollTop);
    expect(await top()).toBeGreaterThan(0);
    await page.setViewportSize({ width: 375, height: 370 });
    await expect.poll(toEnd).toBeLessThan(2);
    const send = page.getByRole("button", { name: "Send" });
    await expect(send).toBeInViewport({ ratio: 1 });
    await page.setViewportSize({ width: 375, height: 667 });
    await expect.poll(toEnd).toBeLessThan(2);
    await expect(send).toBeInViewport({ ratio: 1 });
  });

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
