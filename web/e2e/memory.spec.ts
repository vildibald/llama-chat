import { devices, type Page } from "@playwright/test";

import { answers, expect, list, login, say, stop, test } from "./setup.ts";

const memory = (page: Page) => page.getByRole("dialog", { name: "Memory" });
const notes = (page: Page) =>
  memory(page).getByRole("list", { name: "Notes" }).getByRole("listitem");

async function begin(page: Page): Promise<void> {
  await expect(stop(page)).toBeHidden();
  await list(page).getByRole("link", { name: "New chat" }).click();
  await expect(answers(page)).toHaveCount(0);
}

test("a note is there in the next conversation, until it is deleted", async ({
  page,
}) => {
  await say(page, "note Likes tea");
  await expect(answers(page)).toContainText("Noted: Likes tea");
  await begin(page);
  await say(page, "tools");
  await expect(answers(page)).toContainText(/Told:.*Likes tea/);
  await page.reload();
  await list(page).getByRole("link", { name: "note Likes tea" }).click();
  await answers(page).getByRole("button", { name: "All notes" }).click();
  await expect(notes(page)).toHaveCount(1);

  await notes(page).getByRole("button", { name: "Change" }).click();
  await notes(page).getByLabel("Change the note").fill("Likes coffee");
  await notes(page).getByRole("button", { name: "Save" }).click();
  await expect(notes(page)).toContainText("Likes coffee");
  await memory(page).getByLabel("New note").fill("Lives in Brno");
  await memory(page).getByRole("button", { name: "Add" }).click();
  await expect(notes(page)).toHaveCount(2);
  await expect(memory(page).getByLabel("New note")).toHaveValue("");
  await notes(page).first().getByRole("button", { name: "Delete" }).click();
  await notes(page).getByRole("button", { name: "Delete for good" }).click();
  await expect(notes(page)).toHaveCount(1);
  await expect(notes(page)).toContainText("Lives in Brno");
  await memory(page).getByRole("button", { name: "Close" }).click();
  await begin(page);
  await say(page, "tools");
  await expect(answers(page)).toContainText(/Told:.*Brno/);
  await expect(answers(page)).not.toContainText("tea");

  await list(page).getByRole("button", { name: "Memory" }).click();
  await memory(page).getByRole("button", { name: "Delete all notes" }).click();
  await memory(page).getByRole("button", { name: "Delete all for" }).click();
  await expect(memory(page)).toContainText("There are no notes yet.");
});

test("finds an earlier conversation, unless it is switched off", async ({
  browser,
}, info) => {
  const phone = await browser.newContext(devices["Pixel 7"]);
  const page = await phone.newPage();
  await login(page, `phone-${info.testId}-${info.retry}`);
  const menu = page.getByRole("button", { name: "Conversations" });
  const next = async (): Promise<void> => {
    await menu.click();
    await begin(page);
  };
  await say(page, "The garden hose is 20 m long");
  await expect(answers(page)).toContainText("alpha read");
  await next();
  await say(page, "find hoses");
  await expect(answers(page)).toContainText("garden hose is 20 m long");
  await expect(stop(page)).toBeHidden();

  await menu.click();
  await list(page).getByRole("button", { name: "Memory" }).click();
  const use = memory(page).getByLabel("Use the memory");
  await expect(use).toBeChecked();
  await use.uncheck();
  await expect(memory(page)).toContainText("Now nothing is noted");
  await memory(page).getByRole("button", { name: "Close" }).click();
  await begin(page);
  await say(page, "tools");
  await expect(answers(page)).toContainText("has ");
  await expect(answers(page)).not.toContainText("memory__");
  await phone.close();
});
