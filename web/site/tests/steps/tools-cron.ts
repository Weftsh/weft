// The cron page: a schedule written, read back in words, and the two things made from it.

import { expect, type Page } from "@playwright/test";

import { DESKTOP, PHONE, Then, When } from "./common";

const words = (page: Page) => page.locator("#cron-words");

When("a visitor writes the schedule {string} on a desktop", async ({ page }, schedule: string) => {
  await page.setViewportSize(DESKTOP);
  await page.goto("/tools/cron-healthcheck");
  await expect(words(page)).not.toBeEmpty();
  await page.locator("#cron-expression").fill(schedule);
});

When("they write the schedule {string} there", async ({ page }, schedule: string) => {
  await page.locator("#cron-expression").fill(schedule);
});

When("they open the same schedule on a phone", async ({ page }) => {
  await page.setViewportSize(PHONE);
  await page.reload();
});

Then("the schedule reads {string}", async ({ page }, said: string) => {
  await expect(words(page)).toHaveText(said);
});

Then("its next {int} runs are at {string}, from Monday to Friday", async ({ page }, count: number, time: string) => {
  const runs = await page.locator("#cron-next li").allInnerTexts();
  expect(runs).toHaveLength(count);
  for (const run of runs) expect(run).toMatch(new RegExp(`^(Mon|Tue|Wed|Thu|Fri), .*${time}`));
});

Then("its platform.json calls {string} on {string}", async ({ page }, path: string, schedule: string) => {
  const file = JSON.parse(await page.locator("#cron-file").innerText());
  expect(file.crons).toEqual([{ path, schedule }]);
});

Then("the check asks {string} for {int} within {int} seconds", async ({ page }, url: string, status, seconds) => {
  const check = page.locator("#health-check");
  await expect(check).toContainText(`--max-time ${seconds} ${url}`);
  await expect(check).toContainText(`= ${status} ]`);
});

Then("the schedule is refused, naming {string}", async ({ page }, name: string) => {
  await expect(words(page)).toContainText("Not a schedule Weft takes");
  await expect(words(page).locator("code")).toHaveText(name);
  await expect(page.locator("#cron-file-part")).toBeHidden();
  await expect(page.locator("#cron-next li")).toHaveCount(0);
});
