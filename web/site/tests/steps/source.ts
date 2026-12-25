// What a visitor's browser keeps of where they came from, by the time zone it is in (specs/features/site/pages.feature,
// decision 0028).

import { type CDPSession, expect, type Page } from "@playwright/test";

import { Before, Given, state, Then, When } from "./common";

/** The tab the visitor is in: the scenario's own page until they open a new one. */
let tab: Page | undefined;
let zone = "";
/** The session each tab's time zone was set by: a browser lets no other one change it. */
let sessions = new Map<Page, CDPSession>();

Before(() => {
  tab = undefined;
  sessions = new Map();
  zone = "";
});

/** Puts `page` in the time zone `to`, for every page it opens from here on. */
async function putIn(page: Page, to: string) {
  zone = to;
  const browser = sessions.get(page) ?? (await page.context().newCDPSession(page));
  sessions.set(page, browser);
  await browser.send("Emulation.setTimezoneOverride", { timezoneId: "" });
  await browser.send("Emulation.setTimezoneOverride", { timezoneId: to });
  expect(await page.evaluate(() => Intl.DateTimeFormat().resolvedOptions().timeZone)).toBe(to);
}

/** What each link to sign-in carries, which is the same on all of them. */
async function carried(page: Page): Promise<Record<string, string>> {
  const links = await page
    .locator("a[data-signup]")
    .evaluateAll((all) => all.map((a) => (a as HTMLAnchorElement).href));
  const [first, ...others] = links.map((href) => Object.fromEntries(new URL(href).searchParams));
  expect(first, "a link to sign-in").toBeDefined();
  for (const other of others) expect(other).toEqual(first);
  return first ?? {};
}

Given("a visitor's browser is in the time zone {string}", async ({ page }, to: string) => {
  await putIn(page, to);
});

Given("PostHog left an ID in their browser", async ({ page }) => {
  await page.evaluate(() => {
    localStorage.setItem("ph_phc_test_posthog", '{"distinct_id":"1"}');
    sessionStorage.setItem("ph_phc_test_window_id", '"1"');
    document.cookie = "ph_phc_test_posthog=1;path=/;max-age=600;samesite=lax";
  });
  const left = await page.evaluate(() => [...Object.keys(localStorage), document.cookie].join(" "));
  expect(left, "the source this visit left, and PostHog's").toMatch(/weft:first-touch.*ph_phc_test_posthog=1/);
});

When(
  "their browser is in the time zone {string} and they go on to {string}",
  async ({ page }, to: string, path: string) => {
    await putIn(page, to);
    await page.goto(path);
  },
);

When("they come back in a new tab, to {string}", async ({ page }, path: string) => {
  tab = await page.context().newPage();
  await putIn(tab, zone);
  await tab.goto(path);
});

Then(
  "its sign-up links carry the source {string}, the campaign {string} and where they came from",
  async ({ page }, source: string, campaign: string) => {
    const all = { utm_source: source, utm_campaign: campaign, ref: state.arrivedFrom };
    expect(await carried(tab ?? page)).toEqual(all);
  },
);

Then("its sign-up links carry the source {string} alone", async ({ page }, source: string) => {
  expect(await carried(tab ?? page)).toEqual({ utm_source: source });
});

Then("its sign-up links carry nothing of where they came from", async ({ page }) => {
  expect(await carried(tab ?? page)).toEqual({});
});

Then("neither its storage nor its cookies hold a source or an ID of PostHog's", async ({ page }) => {
  const held = await (tab ?? page).evaluate(() => [...Object.keys(localStorage), ...Object.keys(sessionStorage)]);
  const cookies = (await page.context().cookies()).map((cookie) => cookie.name);
  expect([...held, ...cookies]).toEqual([]);
});
