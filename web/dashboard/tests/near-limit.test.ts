import assert from "node:assert/strict";
import { test } from "node:test";

import NearLimit from "./near-limit.ts";

test("a run names the scenarios that took more than half of their time, the nearest to its limit first", () => {
  const lines: string[] = [];
  const reporter = new NearLimit({ print: (line) => lines.push(line) });
  const ends = (title: string, duration: number, timeout = 30_000) =>
    reporter.onTestEnd({ title, timeout }, { duration });
  ends("Half of it", 15_000);
  // What the settings page's took on main on 25 December 2026, before a slower runner took it past its 30 s (#1124).
  ends("The settings page reads well for everyone, on a desktop and on a phone", 24_300);
  ends("Longer, with a limit of its own", 40_000, 120_000);
  ends("Without a limit", 90_000, 0);
  ends("Out of its time", 30_100);
  reporter.onEnd();
  assert.deepEqual(lines, [
    "These took more than half of the time they have, so a slow machine can take them past it:",
    "  30.1 s of 30 s: Out of its time",
    "  24.3 s of 30 s: The settings page reads well for everyone, on a desktop and on a phone",
  ]);
});

test("a run whose scenarios all keep well inside their time says nothing of it", () => {
  const lines: string[] = [];
  const reporter = new NearLimit({ print: (line) => lines.push(line) });
  reporter.onTestEnd({ title: "Quick", timeout: 30_000 }, { duration: 900 });
  reporter.onEnd();
  assert.deepEqual(lines, []);
});
