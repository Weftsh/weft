// What a visitor types into a tool that works in the browser alone is never told to analytics (decision 0211): PostHog
// is sent the page's address without its fragment, and neither records nor replays what is inside `ph-no-capture`.

import { expect, type Page } from "@playwright/test";
import type { DataTable } from "playwright-bdd";

import { Before, Then, When } from "./common";

/** What one field did with what was typed into it: the address then, and each element that shows it. */
interface Typed {
  readonly field: string;
  readonly word: string;
  readonly address: string;
  readonly shown: { element: string; kept: boolean }[];
}
let typed: Typed[] = [];

Before(() => {
  typed = [];
});

const fieldsOf = (page: Page) => page.locator("main :is(input, textarea)");

/** What each picture on the page draws. The name at its end has threads at most numbers up to 192, 113 among them. */
const drawings = (page: Page) =>
  page.locator("path").evaluateAll((paths) => paths.map((path) => path.getAttribute("d") ?? ""));

/**
 * Every element with `word` in a text, an attribute or a field of its own, and whether analytics leaves it out. Only a
 * picture that is still one of `drawn`, those there before anything was typed, is passed over.
 */
const showing = (page: Page, word: string, drawn: string[]) =>
  page.evaluate(
    ([sought, before]) => {
      const has = (text: string | null) => text?.toLowerCase().includes(sought) ?? false;
      const holds = (el: Element) =>
        [...el.childNodes].some((node) => node.nodeType === Node.TEXT_NODE && has(node.textContent)) ||
        [...el.attributes].some(({ name, value }) => has(value) && !(name === "d" && before.includes(value))) ||
        ((el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) && has(el.value));
      return [...document.querySelectorAll("*")].filter(holds).map((el) => ({
        element: `${el.tagName.toLowerCase()}${el.id && `#${el.id}`}`,
        kept: el.closest(".ph-no-capture") !== null,
      }));
    },
    [word.toLowerCase(), drawn] as const,
  );

When("a visitor types into every field of {string}:", async ({ page }, path: string, table: DataTable) => {
  const rows = table.hashes() as { field: string; typed: string; "looked for": string }[];
  await page.goto(path);
  const names = await fieldsOf(page).evaluateAll((fields) =>
    fields.map((field) => field.closest("label")?.querySelector("span")?.textContent?.trim() ?? field.outerHTML),
  );
  expect(names, "the scenario types into each field the page has, in its order").toEqual(rows.map((row) => row.field));
  for (const [at, row] of rows.entries()) {
    const word = row["looked for"];
    // By way of another page: an address that differs in its fragment alone loads nothing.
    await page.goto("about:blank");
    await page.goto(path);
    const drawn = await drawings(page);
    expect(await showing(page, word, drawn), `"${word}" is on ${path} before it is typed`).toEqual([]);
    await fieldsOf(page).nth(at).fill(row.typed);
    // As the page has it now: `page.url()` hears of a `replaceState` a moment later.
    const address = await page.evaluate(() => location.href);
    typed.push({ field: row.field, word, address, shown: await showing(page, word, drawn) });
  }
});

Then("the page's address holds none of it outside its fragment", async ({}) => {
  expect(typed.length).toBeGreaterThan(0);
  for (const { field, word, address } of typed) {
    const { pathname, search } = new URL(address);
    const told = decodeURIComponent(`${pathname}${search}`.replaceAll("+", " ")).toLowerCase();
    expect(told, `the address after typing into "${field}"`).not.toContain(word.toLowerCase());
  }
});

Then("the page shows it only where analytics does not look", async ({}) => {
  expect(typed.length).toBeGreaterThan(0);
  for (const { field, shown } of typed) {
    expect(shown.length, `"${field}" itself shows what was typed into it`).toBeGreaterThan(0);
    const told = shown.filter(({ kept }) => !kept).map(({ element }) => element);
    expect(told, `outside ph-no-capture after typing into "${field}"`).toEqual([]);
  }
});
