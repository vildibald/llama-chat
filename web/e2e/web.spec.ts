import { devices } from "@playwright/test";

import { answers, expect, login, say, stop, test } from "./setup.ts";

test("searches the web, reads a page and shows both", async ({ page }) => {
  await say(page, "search garden hose");
  const answer = answers(page).last();
  await expect(answer).toContainText("Searched the web for “garden hose”");
  const found = answer.getByRole("list", { name: "Found pages" });
  await expect(found.getByRole("link")).toHaveCount(2);
  const link = found.getByRole("link", { name: /Garden hoses/ });
  await expect(link).toHaveAttribute("href", "http://127.0.0.1:18092/hoses");
  await expect(link).toHaveAttribute("target", "_blank");
  await expect(link).toHaveAttribute("rel", /noopener/);
  await expect(found).toContainText("tea.example Tea <b>");
  await expect(stop(page)).toBeHidden();

  await say(page, "read http://127.0.0.1:18092/hoses");
  const read = answers(page).last().getByRole("list", { name: "Read page" });
  await expect(read.getByRole("link")).toHaveText(
    /127.0.0.1:18092\s+All hoses/,
  );
  await answers(page).last().getByText("web › read").click();
  await expect(answers(page).last()).toContainText(
    "The best hose is **green**",
  );
  await page.reload();
  await expect(page.getByRole("list", { name: "Found pages" })).toBeVisible();
  await expect(read).toBeVisible();
});

test("the browser asks Exa, and otherwise the server searches", async ({
  page,
}) => {
  await say(page, "search browser hose");
  const found = page.getByRole("list", { name: "Found pages" });
  await expect(found.getByRole("link")).toHaveText(/Found by the browser/);
  await expect(stop(page)).toBeHidden();

  // Neither works.
  await say(page, "search nowhere");
  const answer = answers(page).last();
  await expect(stop(page)).toBeHidden();
  await answer.getByText("web › search").click();
  await expect(answer).toContainText("The search does not work at the moment");
});

test("a phone shows the pages without scrolling to the side", async ({
  browser,
}, info) => {
  const phone = await browser.newContext(devices["Pixel 7"]);
  const page = await phone.newPage();
  await login(page, `phone-${info.testId}-${info.retry}`);
  await say(page, "search garden hose");
  const found = page.getByRole("list", { name: "Found pages" });
  await expect(found.getByRole("link")).toHaveCount(2);
  const isTooWide = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth,
  );
  expect(isTooWide).toBe(false);
  await phone.close();
});
