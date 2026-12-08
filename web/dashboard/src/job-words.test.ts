import assert from "node:assert/strict";
import { test } from "node:test";

import type { Job } from "@weft/sdk";

import { jobSaid, size } from "./job-words.ts";

const NOW = 1_800_000_000_000;
const job: Job = {
  id: "bgj_one",
  path: "/api/email",
  state: "waiting",
  size: 14,
  attempts: 0,
  max_attempts: 5,
  created_at: NOW,
};

test("says a queued job waits, and when it is due", () => {
  assert.deepEqual(jobSaid({ ...job, due: NOW + 3_600_000 }, NOW), {
    state: "Waiting",
    tone: "neutral",
    details: ["due in 1 hour", "0 of 5 deliveries", "14 bytes"],
  });
  assert.deepEqual(jobSaid({ ...job, size: 0, due: NOW + 60_000 }, NOW).details, [
    "due in 1 minute",
    "0 of 5 deliveries",
  ]);
  assert.deepEqual(jobSaid({ ...job, due: NOW + 2_000 }, NOW).details[0], "due now");
});

test("says a job the app failed is being tried again, with what it answered", () => {
  const failed = { ...job, attempts: 1, due: NOW + 60_000, last: { at: NOW - 120_000, attempt: 1, status: 500 } };
  assert.deepEqual(jobSaid(failed, NOW), {
    state: "Retrying",
    tone: "busy",
    details: ["due in 1 minute", "answered 500, 2 minutes ago", "1 of 5 deliveries", "14 bytes"],
  });
});

test("says a done job is done, and a dead one dead with why no answer came, and how many deliveries each had", () => {
  const done = { ...job, state: "done" as const, attempts: 1, last: { at: NOW - 1_000, attempt: 1, status: 200 } };
  assert.deepEqual(jobSaid(done, NOW).details, ["answered 200, just now", "1 delivery", "14 bytes"]);
  assert.equal(jobSaid({ ...done, attempts: 3 }, NOW).details[1], "3 deliveries");
  assert.equal(jobSaid(done, NOW).tone, "good");
  const last = { at: NOW - 60_000, attempt: 1, why: "timed out after 300 s" };
  const dead = { ...job, state: "dead" as const, attempts: 1, max_attempts: 1, last };
  assert.deepEqual(jobSaid(dead, NOW), {
    state: "Dead",
    tone: "bad",
    details: ["no answer: timed out after 300 s, 1 minute ago", "1 delivery", "14 bytes"],
  });
});

test("says a payload's size as the CLI does", () => {
  assert.deepEqual([0, 1, 14, 1_023, 1_024, 2_000].map(size), [
    "0 bytes",
    "1 byte",
    "14 bytes",
    "1023 bytes",
    "1 KiB",
    "2 KiB",
  ]);
});
