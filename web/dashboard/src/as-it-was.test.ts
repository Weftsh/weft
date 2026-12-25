// When a page says that it shows its last answers, and how old they are (as-it-was.ts).

import assert from "node:assert/strict";
import { test, type TestContext } from "node:test";

import { reads } from "./answered.ts";
import { asItWas, oldestAt, sayAt } from "./as-it-was.ts";

const OPENED = 1_800_000_000_000;
const SECOND = 1000;
const MINUTE = 60 * SECOND;
const HOUR = 60 * MINUTE;

const clockAt = (t: TestContext, now: number) => t.mock.timers.enable({ apis: ["Date"], now });

test("a page opened on an old answer says so a second later, until that is answered or refused", (t) => {
  clockAt(t, OPENED);
  const waits = reads("servers.list", false, OPENED - 3 * HOUR);
  assert.equal(sayAt(OPENED), OPENED + SECOND);
  assert.equal(oldestAt(OPENED), OPENED - 3 * HOUR);
  waits();
  const refused = reads("servers.list", false);
  assert.equal(sayAt(OPENED), undefined);
  refused();
});

test("of several that wait, the first to be late says when, and the oldest says how old", (t) => {
  clockAt(t, OPENED);
  const newer = reads("servers.list", false, OPENED - 5 * MINUTE);
  t.mock.timers.setTime(OPENED + 400);
  const older = reads("clouds.list", false, OPENED - 3 * HOUR);
  assert.equal(sayAt(OPENED), OPENED + SECOND);
  assert.equal(oldestAt(OPENED), OPENED - 3 * HOUR);
  newer();
  assert.equal(sayAt(OPENED), OPENED + 400 + SECOND);
  older();
  assert.equal(oldestAt(OPENED), undefined);
});

test("an answer is not called old before it is a minute old", (t) => {
  clockAt(t, OPENED);
  const waits = reads("servers.list", false, OPENED - 10 * SECOND);
  assert.equal(sayAt(OPENED), OPENED + 50 * SECOND);
  waits();
});

test("once the old answers are in, one of seconds ago is not named, and the line comes again when that is a minute old", (t) => {
  clockAt(t, OPENED);
  const older = reads("clouds.list", false, OPENED - 3 * HOUR);
  const newer = reads("servers.list", false, OPENED - 20 * SECOND);
  t.mock.timers.setTime(OPENED + 3 * SECOND);
  older();
  assert.equal(asItWas(oldestAt(OPENED) ?? 0, Date.now()), undefined);
  assert.equal(sayAt(OPENED), OPENED + 40 * SECOND);
  t.mock.timers.setTime(OPENED + 40 * SECOND);
  assert.equal(asItWas(oldestAt(OPENED) ?? 0, Date.now()), "Showing this page as it was 1 minute ago. Catching up…");
  newer();
});

test("nothing is said of a part with nothing to show, nor of one that has its own answer and reads again", () => {
  const parts = [reads("servers.list", false), reads("clouds.list", true)];
  assert.equal(sayAt(Date.now()), undefined);
  for (const gone of parts) gone();
});

test("a form opened on a page that has long been there does not make the page old", (t) => {
  clockAt(t, OPENED + HOUR);
  const form = reads("projects.list", false, OPENED);
  assert.equal(sayAt(OPENED), undefined);
  form();
});

test("the line has the words of every other age", () => {
  assert.equal(asItWas(OPENED - 3 * HOUR, OPENED), "Showing this page as it was 3 hours ago. Catching up…");
});
