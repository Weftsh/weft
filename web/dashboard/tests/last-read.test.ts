import assert from "node:assert/strict";
import { test } from "node:test";

import { stamp } from "../src/stamp.ts";
import { lastRead, oldLine, stillAt } from "./last-read.ts";

const MINUTE_MS = 60_000;
const READ = Date.UTC(2026, 11, 23, 23, 54);
const saidAfter = (minutes: number, read = READ) => stamp(read, READ + minutes * MINUTE_MS, "UTC");
const lineAfter = (minutes: number) => `This list is old: last read at ${saidAfter(minutes)}.`;

// Issue 629: every pull request whose CI ran between 23:54 and 23:57 UTC failed, as the step looked for the time alone.
test("a line about an old answer is found before midnight, and after it with the day it then gives", () => {
  assert.equal(lineAfter(3), "This list is old: last read at 23:54.");
  assert.equal(lineAfter(6), "This list is old: last read at Wed 23 Dec 23:54.");
  assert.match(lineAfter(3), oldLine("This list is"));
  assert.match(lineAfter(6), oldLine("This list is"));
  assert.doesNotMatch(lineAfter(6), oldLine("These figures are"));
});

test("an answer is still from when it was once midnight has passed", () => {
  const before = lastRead(lineAfter(3), "This list is");
  assert.match(lastRead(lineAfter(3), "This list is"), stillAt(before));
  assert.match(lastRead(lineAfter(6), "This list is"), stillAt(before));
});

test("another time is not the same, with its day or without, nor is the same time on another day", () => {
  const before = lastRead(lineAfter(3), "This list is");
  assert.doesNotMatch(saidAfter(3, READ + MINUTE_MS), stillAt(before));
  assert.doesNotMatch(saidAfter(6, READ + MINUTE_MS), stillAt(before));
  const withItsDay = lastRead(lineAfter(6), "This list is");
  assert.match(withItsDay, stillAt(withItsDay));
  assert.doesNotMatch("Tue 22 Dec 23:54", stillAt(withItsDay));
  assert.doesNotMatch("23:54", stillAt(withItsDay));
});
