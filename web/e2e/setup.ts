import { expect, test as base, type Page } from "@playwright/test";

export { expect };

export async function login(page: Page, user: string): Promise<void> {
  await page.goto("/");
  await page.getByLabel("Username").fill(user);
  await page.getByLabel("Password").fill("right");
  await page.getByRole("button", { name: "Log in" }).click();
  await expect(page.getByLabel("Message", { exact: true })).toBeVisible();
}

/** Logged in as a user that no other test has. */
export const test = base.extend<{ user: string }>({
  user: [
    async ({ page }, use, info) => {
      const user = `u-${info.testId}-${info.retry}`;
      await login(page, user);
      await use(user);
    },
    { auto: true },
  ],
});

export const answers = (page: Page) =>
  page.getByRole("article", { name: "Answer" });
export const list = (page: Page) =>
  page.getByRole("navigation", { name: "Conversations" });
export const stop = (page: Page) => page.getByRole("button", { name: "Stop" });

export async function say(page: Page, text: string): Promise<void> {
  await page.getByLabel("Message", { exact: true }).fill(text);
  await page.keyboard.press("Enter");
}

/** The list of models, with a section for each kind. */
export async function openModels(page: Page) {
  const button = page.getByRole("button", { name: "Models, " });
  if ((await button.getAttribute("aria-expanded")) === "false") {
    await button.click();
  }
  const kind = (name: string) => page.getByRole("group", { name });
  return {
    chat: kind("Chat model"),
    effort: kind("Effort"),
    image: kind("Image model"),
    video: kind("Video model"),
  };
}
