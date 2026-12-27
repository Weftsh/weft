import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

import { AXE_AT_MOST, LISTED, PAGES_AT_MOST, refusal } from "./pages-opened.ts";

const scenario = (pages: number, axe = 0, passed = true) => ({ titles: ["A tour"], pages, axe, passed });
const listed = [{ title: "A tour", pages: 23, why: "made up" }];

test("a scenario that loads too many pages is refused, however fast it was, and told how to be cut", () => {
  const said = refusal(scenario(23), []) ?? "";
  assert.match(said, /^"A tour" loads 23 pages, and 18 is the most it may\./);
  assert.match(said, /shares one limit of 30 s, and a busy machine takes three times as long/);
  assert.match(said, /a scenario each for the pages, a project's tabs and the team's, as in .*page-reads\.feature/);
  assert.match(said, /no wider limit and no retry/);
  assert.ok(refusal(scenario(PAGES_AT_MOST + 1), []));
});

test("a scenario that runs axe too often is refused, however few pages it loads", () => {
  assert.match(refusal(scenario(4, 8), []) ?? "", /^"A tour" runs axe 8 times, and 6 is the most it may\./);
  assert.ok(refusal(scenario(4, AXE_AT_MOST + 1), []));
});

test("a scenario at both limits is not refused", () => {
  assert.equal(refusal(scenario(18, 6), []), undefined);
});

test("one that failed by itself is still told that it is too long: that may be why", () => {
  assert.match(refusal(scenario(23, 0, false), []) ?? "", /loads 23 pages/);
});

test("a listed scenario may load as many pages as the list says, and no more", () => {
  assert.equal(refusal(scenario(23), listed), undefined);
  assert.match(refusal(scenario(24), listed) ?? "", /loads 24 pages, and 23 is the most it may/);
  assert.match(refusal(scenario(23, 7), listed) ?? "", /runs axe 7 times, and 6 is the most it may/);
});

test("a listed scenario that is inside the limit is refused until it is off the list", () => {
  const said = /loads 10 pages, which every scenario may: take it off LISTED/;
  assert.match(refusal(scenario(10), listed) ?? "", said);
  // It may have stopped before its other pages.
  assert.equal(refusal(scenario(10, 0, false), listed), undefined);
});

test("each row of a listed outline is the outline's", () => {
  const row = { ...scenario(23), titles: ["a.feature", "A feature", "A tour", "A tour at 375 pixels"] };
  assert.equal(refusal(row, listed), undefined);
});

test("every listed scenario is there, and above the limit", () => {
  const features = new URL("../../../specs/features/dashboard/", import.meta.url);
  const lines = readdirSync(features)
    .filter((file) => file.endsWith(".feature"))
    .flatMap((file) => readFileSync(new URL(file, features), "utf8").split("\n"))
    .map((line) => line.trim());
  for (const { title, pages } of LISTED) {
    assert.ok(
      lines.some((line) => line === `Scenario: ${title}` || line === `Scenario Outline: ${title}`),
      `no scenario is called "${title}": take it off LISTED`,
    );
    assert.ok(pages > PAGES_AT_MOST, `"${title}" needs no place on LISTED`);
  }
});

/** Whether a test's code runs axe itself, by the package it comes from too: an import may give it any name. */
const runsAxe = (code: string) => /AxeBuilder|axe-core/.test(code);

test("only the shared step runs axe, as it alone adds to the count that is limited", () => {
  assert.ok(runsAxe("const { violations } = await new AxeBuilder({ page }).analyze();"));
  assert.ok(runsAxe('import Axe from "@axe-core/playwright";'));
  assert.ok(!runsAxe("opened.axe += 1;"));
  const running = readdirSync(import.meta.dirname, { recursive: true, encoding: "utf8" })
    .filter((file) => /\.(ts|mjs)$/.test(file) && file !== "pages-opened.test.ts")
    .filter((file) => runsAxe(readFileSync(join(import.meta.dirname, file), "utf8")));
  assert.deepEqual(
    running,
    [join("steps", "common.ts")],
    'a run of axe outside tests/steps/common.ts is not counted: say "axe finds nothing wrong at desktop and phone widths"',
  );
});
