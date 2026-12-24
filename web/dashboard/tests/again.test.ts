// What tests/again.mjs asks for, counts and leaves behind, without a control plane or a browser.

import assert from "node:assert/strict";
import { test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";

import { asked, counted, picked, said, scenariosOf } from "./again-pick.mjs";
import { start } from "./again.mjs";

const FEATURE = `Feature: Pages

  Scenario: A page opens
    When I open it

  Scenario Outline: A page is <width> wide
    When I open it at <width>

    Examples:
      | width |
      | 1280  |
      | 375   |
`;
// As playwright-bdd 9.2.1 writes them: a scenario by its own line, a row of `Examples` by the row's.
const SPEC = `test('A page opens', async () => {});
const bddFileData = [ // bdd-data-start
  {"pwTestLine":6,"pickleLine":3,"tags":[],"steps":[]},
  {"pwTestLine":12,"pickleLine":11,"tags":[],"steps":[]},
  {"pwTestLine":16,"pickleLine":12,"tags":[],"steps":[]},
]; // bdd-data-end
`;
const known = new Map([["pages.feature", scenariosOf("pages.feature", FEATURE, SPEC)]]);
const places = (...texts: string[]) => asked(texts).places;
const both = picked(places("pages.feature:3", "pages.feature:11"), known);
const opens = picked(places("pages.feature:3"), known);

function report(...specs: { line: number; status: string; message?: string }[]) {
  const file = "pages.feature.spec.js";
  const of = ({ line, status, message }: (typeof specs)[number]) => ({
    file,
    line,
    tests: [
      {
        results: [
          {
            status,
            error: message && { message },
            steps: [{ title: "Given a page" }, { title: "When I open it", error: message && { message } }],
          },
        ],
      },
    ],
  });
  return { errors: [] as { message: string }[], suites: [{ specs: [], suites: [{ specs: specs.map(of) }] }] };
}

test("it takes places, and has bounds of its own", () => {
  const { runs, seconds, ...rest } = asked(["pages.feature:3", "specs/features/dashboard/pages.feature:11"]);
  assert.deepEqual(rest.places, [
    { text: "pages.feature:3", file: "pages.feature", line: 3 },
    { text: "specs/features/dashboard/pages.feature:11", file: "pages.feature", line: 11 },
  ]);
  assert.deepEqual([runs, seconds], [10, 180]);
  assert.equal(asked(["pages.feature:3", "--runs", "3", "--seconds=20"]).runs, 3);
  for (const wrong of [
    [],
    ["pages.feature"],
    ["pages.feature:0"],
    ["specs/features/pages.feature:3"],
    ["pages.feature:3", "--runs", "0"],
    ["pages.feature:3", "--seconds", "soon"],
    ["pages.feature:3", "--run", "3"],
  ]) {
    assert.throws(() => asked(wrong), Error, wrong.join(" "));
  }
});

test("a scenario and a row of Examples are found by their line, each once", () => {
  assert.deepEqual(both, [
    {
      file: "specs/features/dashboard/pages.feature",
      line: 3,
      name: "A page opens",
      spec: "pages.feature.spec.js:6",
    },
    {
      file: "specs/features/dashboard/pages.feature",
      line: 11,
      name: "A page is <width> wide | 1280 |",
      spec: "pages.feature.spec.js:12",
    },
  ]);
  const twice = places("pages.feature:3", "specs/features/dashboard/pages.feature:3");
  assert.equal(picked(twice, known).length, 1);
});

test("every place where no scenario stands is refused by name", () => {
  const wrong = places("pages.feature:3", "pages.feature:6", "none.feature:1");
  assert.throws(() => picked(wrong, known), {
    message:
      "no scenario stands at pages.feature:6 (pages.feature has them at 3, 11, 12)\n" +
      "no scenario stands at none.feature:1 (specs/features/dashboard has no none.feature)",
  });
});

test("a run says which scenario failed, at which step and with what words", () => {
  const failed = report(
    { line: 6, status: "failed", message: "\u001b[31mnot there\u001b[39m" },
    { line: 12, status: "passed" },
  );
  assert.deepEqual(counted(failed, both, { cut: false, code: 1, output: "" }), {
    results: [{ failed: true, words: "When I open it\nnot there" }, { failed: false }],
  });
  const late = report({ line: 6, status: "timedOut", message: "Test timeout of 120000ms exceeded." });
  assert.equal(counted(late, opens, { cut: false, code: 1, output: "" }).results[0]?.failed, true);
});

test("of a run that was cut off, only what had ended counts", () => {
  const cut = report({ line: 6, status: "failed", message: "not there" }, { line: 12, status: "interrupted" });
  const { results, trouble } = counted(cut, both, { cut: true, code: 130, output: "" });
  assert.deepEqual([results[0]?.failed, results[1], trouble], [true, undefined, undefined]);
  assert.deepEqual(counted(undefined, opens, { cut: true, code: null, output: "" }), { results: [undefined] });
});

test("a run with no result is trouble, and says why", () => {
  const none = { ...report(), errors: [{ message: "Error: http://127.0.0.1:4711 is already used" }] };
  const run = { cut: false, code: 1, output: "[WebServer] /bin/sh: weft-control-plane: not found\n" };
  assert.match(counted(none, opens, run).trouble ?? "", /is already used\n.*weft-control-plane: not found/);
  assert.match(counted(undefined, opens, run).trouble ?? "", /ended with 1.*\n.*weft-control-plane: not found/);
  const skipped = report({ line: 6, status: "skipped" });
  assert.match(counted(skipped, opens, { ...run, code: 0 }).trouble ?? "", /no result for pages\.feature:3/);
  const passed = report({ line: 6, status: "passed" });
  assert.match(counted(passed, opens, run).trouble ?? "", /ended with 1/);
});

test("the end says how often each failed, and passes only with a whole run of each", () => {
  const passed = { failed: false };
  const failed = { failed: true, words: "not there" };
  const ended = { runs: 10, seconds: 180 };
  const some = said(
    both,
    [
      [passed, passed],
      [failed, passed],
      [failed, undefined],
    ],
    ended,
  );
  assert.deepEqual(some.scenarios[0], {
    file: "specs/features/dashboard/pages.feature",
    line: 3,
    name: "A page opens",
    runs: 3,
    failed: 2,
    first: "not there",
  });
  assert.deepEqual([some.scenarios[1]?.runs, some.scenarios[1]?.failed, some.passed], [2, 0, false]);
  assert.match(some.text, /pages\.feature:3 A page opens: failed in 2 of 3 runs\n {2}not there/);
  assert.match(some.text, /pages\.feature:11 .*: failed in 0 of 2 runs/);
  assert.equal(said(opens, [[passed]], ended).passed, true);
  assert.equal(said(opens, [[passed]], { ...ended, trouble: "a port is taken" }).passed, false);
  const cut = said(both, [[passed, undefined]], { ...ended, stopped: "the 180 seconds were over" });
  assert.equal(cut.passed, false);
  assert.match(cut.text, /pages\.feature:11 .*: no whole run/);
});

test("what is stopped leaves nothing running, not even a program that does not listen", async () => {
  const deaf = 'process.on("SIGINT", () => {}); setInterval(() => {}, 1000); console.log(process.pid);';
  // As Playwright starts a stand-in: in a group of its own, so a signal to its parent's never reaches it. Both print to
  // the same place, so `ended` comes only once both are gone.
  const parent = `${deaf} require("node:child_process").spawn(process.execPath, ["-e", ${JSON.stringify(deaf)}], {
    detached: true, stdio: ["ignore", "inherit", "inherit"],
  });`;
  const running = start(process.execPath, ["-e", parent], {}, 200);
  const pids = () => running.printed().split("\n").filter(Boolean).map(Number);
  while (pids().length < 2) await sleep(20);
  running.stop();
  const how = await Promise.race([running.ended.then(() => "ended"), sleep(10_000, "still running", { ref: false })]);
  if (how !== "ended")
    pids()
      .slice(1)
      .forEach((pid) => process.kill(pid, "SIGKILL"));
  assert.equal(how, "ended");
});
