import assert from "node:assert/strict";
import { test } from "node:test";

import type { UptimeView } from "@weft/sdk";

import { standing } from "./uptime-words.ts";

const view: UptimeView = { url: "https://shop.weft.sh/", answered: 1439, checked: 1440, checks: [], outages: [] };
const time = (at: number) => `t${at}`;

test("says nothing before the first check", () => {
  assert.equal(standing(view, time), undefined);
});

test("says up, and what the day's checks found when pointed at", () => {
  assert.deepEqual(standing({ ...view, status: "up", since: 5 }, time), {
    tone: "good",
    text: "Up",
    title: "Production answers: 1439 of 1440 checks in the last 24 hours found it up.",
  });
});

test("says down since when, and what the checks find", () => {
  const outages = [{ started: 7, reason: "502" }];
  assert.deepEqual(standing({ ...view, status: "down", since: 7, outages }, time), {
    tone: "bad",
    text: "Down since t7",
    title: "Production is down: checks find 502. 1439 of 1440 checks in the last 24 hours found it up.",
  });
});
