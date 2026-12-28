import { expect, test, type Page } from "@playwright/test";

import { login } from "./setup.ts";

// They all see the same announcements.
test.describe.configure({ mode: "serial" });

const board = (page: Page) =>
  page.getByRole("region", { name: "Announcements" });
const editor = (page: Page) =>
  page.getByRole("dialog", { name: "Announcements" });
const openEditor = (page: Page) =>
  page.getByRole("button", { name: "Edit announcements" });

/** A page of another user, whose clock the test can move. */
async function visit(page: Page, user: string): Promise<Page> {
  const context = await page.context().browser()?.newContext();
  if (!context) {
    throw new Error("no browser");
  }
  const other = await context.newPage();
  await other.clock.install();
  await login(other, user);
  return other;
}

const minute = (page: Page): Promise<void> => page.clock.runFor(61_000);

test("an announcement from the beginning to the end", async ({ page }) => {
  await login(page, "admin-ana");
  const ben = await visit(page, "ben");
  await expect(openEditor(ben)).toHaveCount(0);

  await openEditor(page).click();
  const dialog = editor(page);
  await expect(dialog.getByText("There are no announcements.")).toBeVisible();
  await dialog
    .getByLabel("New announcement")
    .fill("**Down** at [noon](https://status.example/) <b>now</b>");
  await dialog.getByLabel("Kind").selectOption("warning");
  await dialog.getByRole("button", { name: "Publish" }).click();
  await expect(dialog.getByText("Visible")).toBeVisible();
  await expect(board(page)).toContainText("Down at noon");

  // Without loading the page again.
  await ben.getByLabel("Message", { exact: true }).fill("half a message");
  await expect(board(ben)).toHaveText("");
  await minute(ben);
  await expect(board(ben)).toContainText("Down at noon <b>now</b>");
  await expect(board(ben).getByRole("img", { name: "Warning" })).toBeVisible();
  const link = board(ben).getByRole("link", { name: "noon" });
  await expect(link).toHaveAttribute("href", "https://status.example/");
  await expect(ben.getByLabel("Message", { exact: true })).toHaveValue(
    "half a message",
  );

  const closed = ben.waitForResponse((response) =>
    response.url().endsWith("/close"),
  );
  await board(ben).getByRole("button", { name: "Close" }).click();
  expect((await closed).status()).toBe(204);
  await expect(board(ben)).toHaveText("");
  const loaded = ben.waitForResponse("**/api/announcements");
  await ben.reload();
  await loaded;
  await expect(ben.getByLabel("Message", { exact: true })).toBeVisible();
  await expect(board(ben)).toHaveText("");

  await dialog.getByRole("button", { name: "Change" }).click();
  await dialog.getByLabel("Change the announcement").fill("Up again");
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(board(page)).toContainText("Up again");
  await minute(ben);
  await expect(board(ben)).toContainText("Up again");

  await dialog.getByRole("button", { name: "Delete" }).click();
  await dialog.getByRole("button", { name: "Delete for good" }).click();
  await expect(dialog.getByText("There are no announcements.")).toBeVisible();
  await minute(ben);
  await expect(board(ben)).toHaveText("");
});

test("an announcement can be planned", async ({ page }) => {
  await login(page, "admin-ana");
  await openEditor(page).click();
  const dialog = editor(page);
  await dialog.getByLabel("New announcement").fill("Later");
  await dialog.getByLabel("Start").fill("2099-05-01T10:00");
  await dialog.getByLabel("End").fill("2099-05-01T09:00");
  await dialog.getByRole("button", { name: "Publish" }).click();
  await expect(dialog.getByRole("alert")).toContainText("after the start");
  await dialog.getByLabel("End").fill("2099-05-01T11:30");
  await dialog.getByRole("button", { name: "Publish" }).click();
  await expect(dialog.getByText("Planned")).toBeVisible();
  await expect(board(page)).toHaveText("");

  await dialog.getByRole("button", { name: "Change" }).click();
  await expect(dialog.getByLabel("Start")).toHaveValue("2099-05-01T10:00");
  await dialog.getByLabel("Start").fill("");
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(dialog.getByText("Visible")).toBeVisible();
  await expect(board(page)).toContainText("Later");
  await dialog.getByRole("button", { name: "Delete" }).click();
  await dialog.getByRole("button", { name: "Delete for good" }).click();
  await expect(board(page)).toHaveText("");
});
