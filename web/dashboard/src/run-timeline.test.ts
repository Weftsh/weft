import assert from "node:assert/strict";
import { test } from "node:test";

import {
  buildTimeline,
  deployTitle,
  displayElapsed,
  elapsedWords,
  eventsFromLogs,
  fields,
  MAX_PROGRESS_LINE,
  parseProgressLine,
  provisionTerminal,
  withoutEnvChips,
  withoutProgress,
} from "./run-timeline.ts";
import { serverNeedsTimeline } from "./server-needs-timeline.ts";

test("elapsedWords formats seconds, then minutes, then hours", () => {
  assert.equal(elapsedWords(0, 14_000), "14s");
  assert.equal(elapsedWords(0, 65_000), "1m 05s");
  assert.equal(elapsedWords(0, 3_600_000), "1h 00m");
  assert.equal(elapsedWords(0, 3_725_000), "1h 02m");
  assert.equal(elapsedWords(1000, 1000), "0s");
});

test("displayElapsed freezes terminal runs at finishedAt as the clock advances", () => {
  assert.equal(displayElapsed(1_000, 5_000, false, 5_000), "4s");
  assert.equal(displayElapsed(1_000, 5_000, false, 60_000), "4s");
  assert.equal(displayElapsed(1_000, 5_000, false, 3_600_000), "4s");
});

test("displayElapsed omits the timer when a terminal run has no finishedAt", () => {
  assert.equal(displayElapsed(1_000, undefined, false, 60_000), undefined);
  assert.equal(displayElapsed(1_000, undefined, false, 3_600_000), undefined);
});

test("displayElapsed advances with now while the run is still going", () => {
  assert.equal(displayElapsed(1_000, undefined, true, 2_000), "1s");
  assert.equal(displayElapsed(1_000, undefined, true, 65_000), "1m 04s");
});

test("withoutEnvChips drops production and preview duplicates", () => {
  assert.deepEqual(withoutEnvChips(["production", "srv_a", "Preview", "main"]), ["srv_a", "main"]);
  assert.deepEqual(withoutEnvChips([]), []);
});

test("parseProgressLine reads weft:progress fields with spaced sub values", () => {
  assert.equal(parseProgressLine("$ npm ci"), undefined);
  assert.deepEqual(parseProgressLine("weft:progress step=clone"), {
    step: "clone",
    done: false,
    at: 0,
  });
  assert.deepEqual(parseProgressLine("weft:progress step=build sub=Installing dependencies", 10), {
    step: "build",
    subStatus: "Installing dependencies",
    done: false,
    at: 10,
  });
  assert.deepEqual(
    parseProgressLine("weft:progress step=health sub=Waiting on /healthz retry=2 reason=connection refused"),
    {
      step: "health",
      subStatus: "Waiting on /healthz",
      retry: { reason: "connection refused", attempt: 2 },
      done: false,
      at: 0,
    },
  );
  assert.deepEqual(parseProgressLine("weft:progress step=health done"), {
    step: "health",
    done: true,
    at: 0,
  });
});

test("a progress line is read a few characters at a time, however its spaces are laid out", () => {
  // What a build's own command may print into the log the page reads: a line cut at 4096 characters, 2000 of them.
  const lines = [
    `step=build sub=${" ".repeat(4070)}x`,
    `step=build sub=${"x ".repeat(2035)}`,
    `step=build sub=${"done".repeat(1017)} `,
    `${"\t a".repeat(1365)}`,
  ];
  for (const line of lines) {
    let reads = 0;
    fields(line, (index) => {
      reads += 1;
      return line[index];
    });
    assert.ok(reads <= 5 * line.length + 10, `${reads} reads of ${line.length} characters`);
  }
});

test("a value keeps the spaces inside it, and ends before the next field's", () => {
  assert.deepEqual(fields("step=build  sub=a   b c   retry=2 done"), [
    ["step", "build"],
    ["sub", "a   b c"],
    ["retry", "2"],
    ["done", ""],
  ]);
  assert.deepEqual(fields("noise step= sub=a  "), [
    ["noise", ""],
    ["step", ""],
    ["sub", "a"],
  ]);
});

test("a line longer than any the agent writes is a build's own, and moves nothing", () => {
  const start = "weft:progress step=health sub=Waiting on 3000 retry=2 reason=";
  const longest = start + "n".repeat(MAX_PROGRESS_LINE - start.length);
  assert.equal(parseProgressLine(longest)?.step, "health");
  assert.equal(parseProgressLine(`${longest}n`), undefined);
});

test("eventsFromLogs keeps only progress markers in order", () => {
  const events = eventsFromLogs([
    { at: 1, text: "$ npm ci" },
    { at: 2, text: "weft:progress step=build sub=Installing" },
    { at: 3, text: "weft:progress step=build retry=2 reason=network" },
  ]);
  assert.equal(events.length, 2);
  assert.equal(events[0]?.subStatus, "Installing");
  assert.deepEqual(events[1]?.retry, { reason: "network", attempt: 2 });
});

test("withoutProgress leaves out the lines that start with the marker, read by the timeline or not", () => {
  const own = [{ text: "$ npm ci" }, { text: "docs: weft:progress step=build is Weft's" }, { text: "" }];
  const weft = [
    { text: "weft:progress step=health sub=Waiting on 24668 retry=1 reason=not listening yet" },
    { text: "weft:progress" },
    { text: `weft:progress step=build sub=${"n".repeat(MAX_PROGRESS_LINE)}` },
  ];
  assert.deepEqual(withoutProgress([...weft, ...own, ...weft]), own);
  assert.deepEqual(withoutProgress(weft), []);
});

test("a fresh building deploy starts on Clone with step 1 of 4", () => {
  const view = buildTimeline({
    kind: "deploy",
    title: deployTitle("main", "abcdef012345"),
    chips: ["main"],
    startedAt: 1000,
    waiting: "Starting",
  });
  assert.equal(view.title, "main@abcdef0");
  assert.equal(view.state, "running");
  assert.equal(view.stepOf, 1);
  assert.equal(view.stepTotal, 4);
  assert.equal(view.steps[0]?.state, "active");
  assert.equal(view.steps[0]?.subStatus, "Starting");
});

test("progress markers advance steps and show live sub-status on the active one", () => {
  const view = buildTimeline({
    kind: "deploy",
    title: "main",
    chips: ["main"],
    startedAt: 1000,
    events: [
      { step: "clone", at: 1100, done: true },
      { step: "build", at: 1200, done: false, subStatus: "npm ci" },
    ],
  });
  assert.equal(view.stepOf, 2);
  assert.equal(view.steps[0]?.state, "complete");
  assert.equal(view.steps[1]?.state, "active");
  assert.equal(view.steps[1]?.subStatus, "npm ci");
});

test("a retry shows an active branch; recovery collapses to a ↻ N pill", () => {
  const retrying = buildTimeline({
    kind: "deploy",
    title: "main",
    chips: [],
    startedAt: 1000,
    events: [
      { step: "clone", at: 1100, done: true },
      { step: "build", at: 1200, done: false },
      { step: "build", at: 1300, done: false, retry: { reason: "registry timeout", attempt: 2 } },
    ],
  });
  assert.equal(retrying.steps[1]?.state, "active");
  assert.deepEqual(retrying.steps[1]?.retry, { reason: "registry timeout", attempt: 2 });
  assert.equal(retrying.steps[1]?.retryCount, 2);

  const recovered = buildTimeline({
    kind: "deploy",
    title: "main",
    chips: [],
    startedAt: 1000,
    events: [
      { step: "clone", at: 1100, done: true },
      { step: "build", at: 1200, done: false },
      { step: "build", at: 1300, done: false, retry: { reason: "registry timeout", attempt: 2 } },
      { step: "build", at: 1400, done: true },
      { step: "health", at: 1500, done: false, subStatus: "GET /" },
    ],
  });
  assert.equal(recovered.steps[1]?.state, "complete");
  assert.equal(recovered.steps[1]?.retry, undefined);
  assert.equal(recovered.steps[1]?.retryCount, 2);
  assert.equal(recovered.steps[2]?.state, "active");
  assert.equal(recovered.steps[2]?.subStatus, "GET /");
});

test("a failed terminal marks the current step failed and leaves later ones pending", () => {
  const view = buildTimeline({
    kind: "deploy",
    title: "main",
    chips: [],
    startedAt: 1000,
    finishedAt: 2000,
    terminal: "failed",
    events: [
      { step: "clone", at: 1100, done: true },
      { step: "build", at: 1200, done: false, subStatus: "tsc" },
    ],
  });
  assert.equal(view.state, "failed");
  assert.deepEqual(
    view.steps.map((s) => s.state),
    ["complete", "failed", "pending", "pending"],
  );
});

test("ready snaps every step to complete with no live sub-status", () => {
  const view = buildTimeline({
    kind: "deploy",
    title: "main",
    chips: ["srv_a"],
    startedAt: 1000,
    finishedAt: 5000,
    terminal: "ready",
    events: [
      { step: "clone", at: 1100, done: true },
      { step: "build", at: 2000, done: true },
      { step: "health", at: 3000, done: true },
      { step: "cutover", at: 4000, done: true },
    ],
  });
  assert.equal(view.state, "ready");
  assert.ok(view.steps.every((s) => s.state === "complete" && s.subStatus === undefined));
  assert.equal(view.stepOf, 4);
  // Only what the deploy has seen: the certificate is the router's, and may come later.
  assert.deepEqual(
    view.steps.map((s) => s.name),
    ["Clone", "Build", "Health check", "Cutover"],
  );
});

test("API timeline is used when no log events refine it", () => {
  const view = buildTimeline({
    kind: "deploy",
    title: "ignored",
    chips: [],
    startedAt: 0,
    api: {
      kind: "deploy",
      title: "main@abc",
      started_at: 50,
      elapsed: "1s",
      current_index: 0,
      chips: ["main"],
      steps: [
        { id: "clone", name: "Clone", state: "active", sub_status: "Starting" },
        { id: "build", name: "Build", state: "pending" },
        { id: "health", name: "Health check", state: "pending" },
        { id: "cutover", name: "Cutover", state: "pending" },
      ],
    },
  });
  assert.equal(view.title, "main@abc");
  assert.equal(view.startedAt, 50);
  assert.equal(view.steps[0]?.subStatus, "Starting");
});

test("API production chip is stripped; finished_at is kept for a frozen terminal elapsed", () => {
  const view = buildTimeline({
    kind: "deploy",
    title: "ignored",
    chips: ["production"],
    startedAt: 0,
    terminal: "ready",
    api: {
      kind: "deploy",
      title: "main",
      started_at: 1_000,
      finished_at: 5_000,
      elapsed: "4s",
      current_index: 3,
      chips: ["production", "srv_a"],
      steps: [
        { id: "clone", name: "Clone", state: "complete" },
        { id: "build", name: "Build", state: "complete" },
        { id: "health", name: "Health check", state: "complete" },
        { id: "cutover", name: "Cutover", state: "complete" },
      ],
    },
  });
  assert.deepEqual(view.chips, ["srv_a"]);
  assert.equal(view.finishedAt, 5_000);
  assert.equal(displayElapsed(view.startedAt, view.finishedAt, false, 99_000), "4s");
});

test("terminal API timeline without finished_at omits a ticking elapsed", () => {
  const view = buildTimeline({
    kind: "deploy",
    title: "main",
    chips: [],
    startedAt: 1_000,
    terminal: "ready",
    api: {
      kind: "deploy",
      title: "main",
      started_at: 1_000,
      current_index: 3,
      steps: [
        { id: "clone", name: "Clone", state: "complete" },
        { id: "build", name: "Build", state: "complete" },
        { id: "health", name: "Health check", state: "complete" },
        { id: "cutover", name: "Cutover", state: "complete" },
      ],
    },
  });
  assert.equal(view.finishedAt, undefined);
  assert.equal(displayElapsed(view.startedAt, view.finishedAt, false, 40 * 60_000), undefined);
});

test("provision steps; idle online needs no card", () => {
  assert.equal(serverNeedsTimeline("online", false), false);
  assert.equal(serverNeedsTimeline("online", true), false);
  assert.equal(serverNeedsTimeline("provisioning", false), true);
  // Connected, it waits for a person, until this page installs it.
  assert.equal(serverNeedsTimeline("not installed", false), false);
  assert.equal(serverNeedsTimeline("not installed", true), true);
  assert.equal(provisionTerminal("provisioning"), undefined);
  assert.equal(provisionTerminal("online"), "ready");

  const provisioning = buildTimeline({
    kind: "provision",
    title: "srv_new",
    chips: ["hetzner"],
    startedAt: 10,
    waiting: "Waiting for the server",
  });
  assert.equal(provisioning.steps[0]?.state, "active");
  assert.equal(provisioning.steps[0]?.name, "Create server");
  assert.equal(provisioning.steps[2]?.id, "edge");

  const connected = buildTimeline({
    kind: "provision",
    connected: true,
    title: "srv_new",
    chips: [],
    startedAt: 10,
    events: eventsFromLogs([{ at: 11, text: "weft:progress step=edge" }]),
  });
  assert.deepEqual(
    connected.steps.map((step) => step.name),
    ["Install runtime", "Connect edge", "Ready"],
  );
  assert.equal(connected.stepOf, 2);
});
