import { devices, expect, test, type Page } from "@playwright/test";

import { answers, login, openModels, say, stop } from "./setup.ts";

const opener = (page: Page) =>
  page.getByRole("button", { name: "Preferred models" });
const editor = (page: Page) =>
  page.getByRole("dialog", { name: "Preferred models" });

test("an admin prefers a model, and users can take another one", async ({
  page,
  browser,
}) => {
  const phone = await browser.newContext(devices["Pixel 7"]);
  const ben = await phone.newPage();
  await login(ben, "ben-prefers");
  await ben.getByRole("button", { name: "Conversations" }).click();
  await expect(ben.getByRole("button", { name: "Log out" })).toBeVisible();
  await expect(opener(ben)).toHaveCount(0);

  await login(page, "admin-prefers");
  await opener(page).click();
  const changes = editor(page).getByLabel("Changed pictures");
  await expect(changes).toHaveValue("");
  // Only those that can do it.
  await expect(
    editor(page).getByLabel("New pictures").getByRole("option"),
  ).toHaveText(["None, the chat model chooses", "painter"]);
  await changes.selectOption("masker");
  await editor(page).getByRole("button", { name: "Save" }).click();
  await expect(editor(page)).toHaveCount(0);
  const { image: own } = await openModels(page);
  await expect(own).toContainText("masker only changes pictures, preferred");

  await ben.reload();
  const { image } = await openModels(ben);
  await expect(image.getByLabel("Automatic")).toBeChecked();
  await expect(image).toContainText("masker only changes pictures, preferred");
  await ben.keyboard.press("Escape");
  await say(ben, "draw");
  await expect(answers(ben)).toContainText("Made with painter");
  await expect(stop(ben)).toBeHidden();
  await say(ben, "change usual");
  await expect(answers(ben).last()).toContainText("Made with masker");
  await expect(stop(ben)).toBeHidden();
  await openModels(ben);
  await image.getByLabel("upscaler").check();
  await ben.keyboard.press("Escape");
  await say(ben, "change usual");
  await expect(answers(ben).last()).toContainText("Made with upscaler");
  await phone.close();

  await opener(page).click();
  await expect(changes).toHaveValue("masker");
  await changes.selectOption("");
  await editor(page).getByRole("button", { name: "Save" }).click();
  await expect(editor(page)).toHaveCount(0);
  await openModels(page);
  await expect(own).not.toContainText("preferred");
});
