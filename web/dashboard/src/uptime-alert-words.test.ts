import assert from "node:assert/strict";
import { test } from "node:test";

import { delayState, pauseState } from "./uptime-alert-words.ts";

const team = (seconds: number, pause = true) => ({
  downtime_alert_delay_seconds: seconds,
  pause_alerts_during_deploy: pause,
});

test("a delay left to the team says the team's", () => {
  assert.equal(delayState(undefined, team(300)), "5 minutes, as the team has it.");
  assert.equal(delayState(undefined, team(60)), "1 minute, as the team has it.");
  assert.equal(delayState(undefined, team(90)), "90 seconds, as the team has it.");
});

test("a delay of the project's own says so, whatever the team has", () => {
  assert.equal(delayState(900, team(300)), "15 minutes (override).");
  assert.equal(delayState(60, undefined), "1 minute (override).");
  assert.equal(delayState(90, undefined), "90 seconds (override).");
});

test("a pause left to the team says the team's", () => {
  assert.equal(pauseState(undefined, team(300, true)), "On: deploys pause uptime mail, as the team has it.");
  assert.equal(pauseState(undefined, team(300, false)), "Off: deploys do not pause uptime mail, as the team has it.");
});

test("a pause of the project's own says only what happens", () => {
  assert.equal(pauseState(true, team(300, false)), "On: deploys pause uptime mail.");
  assert.equal(pauseState(false, undefined), "Off: deploys do not pause uptime mail.");
});

test("until the team's settings are known, only that the team decides", () => {
  assert.equal(delayState(undefined, undefined), "Team default.");
  assert.equal(pauseState(undefined, undefined), "Team default.");
});
