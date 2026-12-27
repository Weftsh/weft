// Steps every dashboard feature shares: opening it, signing in and out through the GitHub stand-in, reading the
// page, and the checks every page passes (axe, and checkboxes and radio buttons a thumb can hit, at desktop and
// phone widths, nothing scrolling sideways).

import AxeBuilder from "@axe-core/playwright";
import { expect, type Locator, type Page } from "@playwright/test";
import { smallTargets } from "@weft/guardrails";
import { createBdd } from "playwright-bdd";

import { controls, unclear } from "./agent-reading.ts";
import { asOperator, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const DESKTOP = { width: 1280, height: 800 };
const PHONE = { width: 375, height: 844 };

Given("octocat is a member of the team", async ({ request }) => {
  await asOperator(request, "POST", "/v1/members", { login: "octocat" });
});

Given("the team has a project {string} from {string}", async ({ request }, name: string, repo: string) => {
  await asOperator(request, "POST", "/v1/projects", { name, repo }, [409]);
});

// "I open the variables of …": a project's page at one tab, signed in through the GitHub stand-in, once the tab
// has read what it shows.
When(
  "I open the {word} of {string} signed in as {string}",
  async ({ page }, tab: string, name: string, login: string) => {
    await page.goto(`/project/?name=${encodeURIComponent(name)}&tab=${tab}`);
    // A later step that re-opens a tab (auto-deploy off, then Settings again) still says "signed in as":
    // the session is already there, so there is no GitHub link — only Sign out.
    const github = page.getByRole("link", { name: "Continue with GitHub" });
    const signedOut = page.getByRole("button", { name: "Sign out" });
    await expect(github.or(signedOut).first()).toBeVisible();
    if (await github.isVisible()) {
      await github.click();
      await page.getByLabel("GitHub login").fill(login);
      await page.getByRole("button", { name: "Sign in" }).click();
    }
    const label = tab.charAt(0).toUpperCase() + tab.slice(1);
    await expect(page.getByRole("link", { name: label, exact: true })).toHaveAttribute("aria-current", "page");
    await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  },
);

When("I open the dashboard", async ({ page }) => {
  await page.goto("/");
});

When("I sign in with GitHub as {string}", async ({ page }, login: string) => {
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
});

// Once the page has read what it shows: a step after it (a browser agent pressing "Roll back", say) must not race
// the list it acts on.
When("I open the project {string} signed in as {string}", async ({ page }, name: string, login: string) => {
  await page.goto(`/project/?name=${encodeURIComponent(name)}`);
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
  // Each stage (the session, the project, its deployments) shows `aria-busy` until the next has rendered in its
  // place, so none at all means the page has read everything it shows, or said why it could not.
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
});

When("I sign out", async ({ page }) => {
  await page.getByRole("button", { name: "Sign out" }).click();
});

Then("I see {string}", async ({ page }, text: string) => {
  await expect(page.getByText(text).first()).toBeVisible();
});

// A form whose answer is then on the page (a new row, the section's new state) closes once done, and the button
// that opened it has the focus, so whoever typed in it carries on from there.
async function closed(page: Page, form: string): Promise<void> {
  await expect(page.getByRole("form", { name: form, exact: true })).toHaveCount(0);
  await expect(page.locator(":focus")).toHaveAttribute("aria-expanded", "false");
}

Then("the {string} form closes", async ({ page }, form: string) => {
  await closed(page, form);
});

Then("the {string} form closes, saying {string}", async ({ page }, form: string, said: string) => {
  await closed(page, form);
  await expect(page.getByRole("status").filter({ hasText: said })).toBeVisible();
});

Then("the refusal shows {string} as code, as the API wrote it between backticks", async ({ page }, text: string) => {
  const refusal = page.getByRole("alert").filter({ hasText: text });
  await expect(refusal.locator("code", { hasText: text })).toBeVisible();
  await expect(refusal).not.toContainText("`");
});

Then("axe finds nothing wrong at desktop and phone widths", async ({ page, opened }) => {
  for (const size of [DESKTOP, PHONE]) {
    await page.setViewportSize(size);
    opened.axe += 1;
    const { violations } = await new AxeBuilder({ page }).analyze();
    const found = violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`);
    expect(found, `at ${size.width}px`).toEqual([]);
    expect(unclear(await controls(page)), `what a browser agent cannot tell apart at ${size.width}px`).toEqual([]);
    expect(await smallTargets(page), `too small for a thumb at ${size.width}px`).toEqual([]);
  }
});

Then("nothing scrolls sideways on a phone", async ({ page }) => {
  await page.setViewportSize(PHONE);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(0);
});

/** A word Weft did not write (an address, a branch, a program's name), with nowhere in it to break a line. */
export const longWord = (characters: number) => "w".repeat(characters);

Then("I see the word of {int} characters", async ({ page }, characters: number) => {
  await expect(page.getByText(longWord(characters))).toBeVisible();
});

// Text breaks inside a word where nothing else fits (`globals.css`), which a narrow column must not do to our own words.
Then("on a phone, {string} is drawn on one line", async ({ page }, words: string) => {
  await page.setViewportSize(PHONE);
  const lines = await page.getByText(words, { exact: true }).evaluateAll((drawn) =>
    drawn.map((element) => {
      const range = document.createRange();
      range.selectNodeContents(element);
      return new Set([...range.getClientRects()].map((rect) => Math.round(rect.top))).size;
    }),
  );
  expect(lines, `where "${words}" is drawn`).not.toHaveLength(0);
  expect(Math.max(...lines), `lines "${words}" is drawn on`).toBe(1);
});

/** The words of `words`, where it is drawn, that stand on more than one line. */
const splitWords = (page: Page, words: string) =>
  page.getByText(words).evaluate((element) => {
    const found: string[] = [];
    const texts = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
    while (texts.nextNode()) {
      const range = document.createRange();
      for (const word of (texts.currentNode.textContent ?? "").matchAll(/[\p{L}\d]+/gu)) {
        range.setStart(texts.currentNode, word.index);
        range.setEnd(texts.currentNode, word.index + word[0].length);
        if (range.getClientRects().length > 1) found.push(word[0]);
      }
    }
    return found;
  });

Then("on a desktop, no word of {string} is split", async ({ page }, words: string) => {
  await page.setViewportSize(DESKTOP);
  expect(await splitWords(page, words), `words of "${words}" on more than one line`).toEqual([]);
});

// The widths between are where a row that is stacked on a phone first stands side by side, with the least room for it.
Then(
  "from desktop to phone widths, no word of {string} is split and nothing scrolls sideways",
  async ({ page }, words: string) => {
    for (const size of [DESKTOP, { width: 800, height: 800 }, { width: 640, height: 800 }, PHONE]) {
      await page.setViewportSize(size);
      expect(await splitWords(page, words), `words of "${words}" on more than one line at ${size.width}px`).toEqual([]);
      const past = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
      expect(past, `pixels past the page's edge at ${size.width}px`).toBeLessThanOrEqual(0);
    }
  },
);

// What runs out of its own box is cut off by a row that hides it, where no sideways scroll tells of it: a branch did, on
// Deployments and in its badge on Projects. So every line of the words is held against every box they stand in.
Then("all of {string} can be read at desktop and phone widths", async ({ page }, words: string) => {
  const drawn = page.getByText(words);
  await expect(drawn.first()).toBeVisible();
  for (const size of [DESKTOP, PHONE]) {
    await page.setViewportSize(size);
    const past = await drawn.evaluateAll((elements) =>
      elements.map((element) => {
        const range = document.createRange();
        range.selectNodeContents(element);
        const right = Math.max(...[...range.getClientRects()].map((line) => line.right));
        const boxes: number[] = [];
        for (let box: Element | null = element; box; box = box.parentElement)
          boxes.push(box.getBoundingClientRect().right);
        return Math.round(right - Math.min(...boxes));
      }),
    );
    expect(Math.max(...past), `pixels of "${words}" past the box it stands in at ${size.width}px`).toBeLessThanOrEqual(
      0,
    );
  }
});

Then("the button {string} is in view", async ({ page }, name: string) => {
  await expect(page.getByRole("button", { name, exact: true })).toBeInViewport({ ratio: 1 });
});

// The tabs scroll sideways inside their row on a phone; the one that is open must not start out of sight.
Then("opened on a phone, the open tab {string} is in view", async ({ page }, label: string) => {
  await page.setViewportSize(PHONE);
  // Opened anew, not reloaded: a reload may put back how far down an earlier step had scrolled.
  await page.goto(page.url());
  const tab = page.getByRole("link", { name: label, exact: true });
  await expect(tab).toHaveAttribute("aria-current", "page");
  await expect(tab).toBeInViewport({ ratio: 1 });
});

/** What a control is filled with. */
const filledWith = (control: Locator) => control.evaluate((el) => getComputedStyle(el).backgroundColor);

/** A colour of the theme, by its name there, as the browser says it. */
const themed = (page: Page, name: string) =>
  page.evaluate((colour) => {
    const probe = document.body.appendChild(document.createElement("i"));
    probe.style.backgroundColor = `var(--${colour})`;
    const said = getComputedStyle(probe).backgroundColor;
    probe.remove();
    return said;
  }, name);

Then("{string} is a quiet button", async ({ page }, name: string) => {
  const button = page.getByRole("button", { name, exact: true });
  await expect(button).toBeVisible();
  await page.mouse.move(0, 0);
  expect([await themed(page, "primary"), await themed(page, "danger")]).not.toContain(await filledWith(button));
});

Then("{string} is the page's one filled button", async ({ page }, name: string) => {
  // A button under the mouse is filled a little lighter.
  await page.mouse.move(0, 0);
  const primary = await themed(page, "primary");
  const buttons = page.getByRole("main").getByRole("button");
  await expect(buttons.filter({ hasText: name })).toBeVisible();
  await expect
    .poll(async () => {
      const filled = [];
      for (const button of await buttons.all())
        if ((await filledWith(button)) === primary) filled.push(await button.innerText());
      return filled;
    })
    .toEqual([name]);
});
