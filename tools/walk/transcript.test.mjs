// What a step writes down is the same whatever runs beside it: node --test tools/walk/*.test.mjs
import assert from "node:assert/strict";
import { execFile, execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { promisify } from "node:util";

/**
 * The transcript of one step that runs `body`, in a process of its own: an area ends its process. To `end`, -1 for its result
 * too. `program` is a shell script that stands in for `weft`.
 */
function transcript(body, end = -2, program = "exit 0") {
  const out = fs.mkdtempSync(path.join(os.tmpdir(), "walk-transcript-"));
  try {
    fs.mkdirSync(path.join(out, "target/debug"), { recursive: true });
    fs.writeFileSync(path.join(out, "target/debug/weft"), `#!/bin/sh\n${program}\n`, { mode: 0o755 });
    execFileSync(process.execPath, ["--no-warnings", "--input-type=module", "-e", `
      import { mock } from "node:test";
      import { area, done, equal, quietly, step, together, write } from ${JSON.stringify(new URL("./transcript.mjs", import.meta.url).href)};
      import { run, weft } from ${JSON.stringify(new URL("./send.mjs", import.meta.url).href)};
      const turn = () => new Promise((yes) => setImmediate(yes));
      area("one", "One");
      await step("a step", async () => { ${body} });
      done();`], { env: { ...process.env, WALK_OUT: out, WEFT_E2E: out, WALK_TREE: out, WALK_PATIENCE: "0.5" }, stdio: "pipe" });
    return fs.readFileSync(path.join(out, "raw/one.txt"), "utf8").split("\n").slice(3, end);
  } finally {
    fs.rmSync(out, { recursive: true, force: true });
  }
}

test("writes down what is done beside something quiet", () => {
  const body = `
    let end = false;
    const asking = (async () => { while (!end) await quietly(async () => { write("asked again"); await turn(); }); })();
    write("a deploy");
    await turn();
    write("its answer");
    end = true;
    await asking;
    write("after");`;
  assert.deepEqual(transcript(body), ["a deploy", "its answer", "after"]);
});

test("writes nothing of what is quiet, however deep, nor of several quiet at once", () => {
  const body = `
    await quietly(async () => { await quietly(turn); await turn(); write("quiet still"); });
    await together([async () => write("first"), () => quietly(async () => write("second")), async () => write("third")]);`;
  assert.deepEqual(transcript(body), ["first", "third"]);
});

test("a list that a check refuses is whole in the transcript, however long, and the step's line says so", () => {
  const faults = Array.from({ length: 40 }, (_, i) => `/page-${i} at 375: scrolls 12 px sideways`);
  const refused = (list) => transcript(`equal(${JSON.stringify(list)}, [], "faults");`, -1);
  const said = refused(faults);
  assert.match(said.pop(), /^-> FAIL .*\/page-0 at 375.*\.\.\. \(whole in raw\/one\.txt\)$/);
  assert.deepEqual(JSON.parse(said.join("\n").replace("faults, whole: ", "")), faults);
  // What the step's line holds whole is not said twice.
  assert.deepEqual(refused(faults.slice(0, 1)), [`-> FAIL     a step: faults: wanted [], got ["${faults[0]}"]`]);
});

test("a command that its limit ends says so, in its exit line and in the error for it", () => {
  // Its limit is over once it has printed, which it says with a signal, and not before, however long that took it.
  const hangs = "sleep 3; echo so far; kill -USR2 $PPID; exec sleep 60";
  const onSignal = `
    mock.timers.enable({ apis: ["setTimeout"] });
    process.on("SIGUSR2", () => mock.timers.tick(2_000));`;
  assert.deepEqual(transcript(`${onSignal}
    const ran = await run("sh", ["-c", "${hangs}"], { timeout: 4_000 });
    write(JSON.stringify([ran.code, ran.out, ran.all]));`), [
    `$ sh -c '${hangs}'`, "  so far", "  = SIGKILL (its limit of 2 s ended it)", JSON.stringify([null, "so far\n", "its limit of 2 s ended it: so far\n"]),
  ]);
  assert.deepEqual(transcript(`${onSignal}
    await weft("projects list", { code: 0, token: "made-up", timeout: 4_000 });`, -1, hangs).slice(1), [
    "  so far", "  = SIGKILL (its limit of 2 s ended it)",
    "-> FAIL     a step: `weft projects list` ended SIGKILL, not 0: its limit of 2 s ended it: so far | ",
  ]);
});

test("a command that ends any other way says nothing of a limit, killed by another or not", () => {
  for (const [how, ended] of [["exit 0", "0"], ["exit 3", "3"], ["kill -9 $$", "SIGKILL"], ["kill -15 $$", "SIGTERM"]]) {
    assert.deepEqual(transcript(`write(JSON.stringify((await run("sh", ["-c", "${how}"])).all));`), [`$ sh -c '${how}'`, `  = ${ended}`, '""'], how);
  }
  assert.equal(transcript('await weft("projects list", { code: 0, token: "made-up" });', -1, "kill -9 $$").pop(), "-> FAIL     a step: `weft projects list` ended SIGKILL, not 0: ");
});

/**
 * The lines that `steps` leave in the job's log, at a twentieth of their times, in a process of its own: `building` is a
 * deployment that never ends, as its control plane has it. Every one is started at once, since most of what they do is wait.
 *
 * A wait that must begin before a short limit is over rests on no real time: its step begins with `held`, which stands still
 * for longer than that limit, as a busy machine may, and runs in `onClock`, whose clock goes on only when all that could
 * begin has begun.
 */
async function ended(steps) {
  const out = fs.mkdtempSync(path.join(os.tmpdir(), "walk-ended-"));
  try {
    const { stdout } = await promisify(execFile)(process.execPath, ["--no-warnings", "--input-type=module", "-e", `
      import http from "node:http";
      import { mock } from "node:test";
      import { area, built, done, notHere, PATIENCE, sleep, step, until } from ${JSON.stringify(new URL("./lib.mjs", import.meta.url).href)};
      const control = http.createServer((req, res) => res.end(JSON.stringify(req.url.endsWith("/logs") ? { lines: [{ seq: 0, text: "npm install" }] } : [{ id: "rev_one", status: "building", error: null }])));
      await new Promise((yes) => control.listen(0, "127.0.0.1", yes));
      const building = { token: "made-up", base: "http://127.0.0.1:" + control.address().port };
      const passes = (seconds) => sleep(seconds * 1000 * PATIENCE);
      const after = (seconds, from = Date.now()) => () => Date.now() - from > seconds * 1000 * PATIENCE;
      const held = () => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 1_100);
      const onClock = async (fn) => {
        mock.timers.enable({ apis: ["Date", "setTimeout"], now: Date.now() });
        let over = false;
        const going = fn().finally(() => { over = true; });
        while (!over) {
          await new Promise((yes) => setImmediate(yes));
          mock.timers.tick(10);
        }
        return going;
      };
      area("one", "One");
      ${steps}
      done();`], { env: { ...process.env, WALK_OUT: out, WEFT_E2E: out, WALK_PATIENCE: "0.05" } });
    return stdout.split("\n").filter((line) => /^\[one\] (?!finished)/.test(line));
  } finally {
    fs.rmSync(out, { recursive: true, force: true });
  }
}
/**
 * A step says that its limit of `limit` seconds ended its wait for `what`, begun `spent` seconds after the step or later,
 * and how long that was. A busy machine makes every time longer, so it is held against what the same step says it took.
 */
const cut = (what, limit, spent = 0) => (said) => {
  const line = new RegExp(`^\\[one\\] FAIL +a step: (?:took longer than ${limit} s; )?${what}: not within ([\\d.]+) s, when the step's ${limit} s were over: give the step more than its waits, or no limit of its own.*\\(([\\d.]+) s\\)$`, "m");
  assert.match(said, line);
  const [waited, took] = line.exec(said).slice(1).map(Number);
  assert.ok(waited >= (limit - spent) / 2 && waited + spent <= took + 0.1, `waited ${waited} s of the ${took} s of a step that spent ${spent} s before`);
};
/** The same of a wait whose own time, `own` seconds, was over before, while what it asked had not answered: how long it was at it. */
const stillAsking = (what, own, limit) => (said) => {
  const line = new RegExp(`^\\[one\\] FAIL +a step: (?:took longer than ${limit} s; )?${what}: not within ${own} s, and was still asking after ([\\d.]+) s, when the step's ${limit} s were over \\(`, "m");
  assert.match(said, line);
  const waited = Number(line.exec(said)[1]);
  assert.ok(waited >= limit / 2, `waited ${waited} s in a step of ${limit} s`);
};
const BECAME = /; rev_one is building, its error: none, its build's output ends: npm install \(/;
const CASES = {
  "a deploy that may take longer than its step (#1094)": {
    steps: `await step("a step", () => built("shop", building), { timeout: 120_000 });`,
    says: [cut("shop's deployment to end", 6), BECAME],
  },
  "a wait as long as its step, in a helper of the area (cutoff.mjs)": {
    steps: `const ends = (one) => built("cut", { id: one, ...building, timeout: 120_000 });
      await step("a step", async () => { await passes(2); await ends("rev_one"); }, { timeout: 120_000 });`,
    says: [cut("cut's deployment to end", 6, 0.1), BECAME],
  },
  "two waits that are longer than their step together (previews.mjs)": {
    steps: `await step("a step", async () => {
        await until("the first", after(40), { timeout: 110_000 });
        await until("the second", () => false, { timeout: 110_000 });
      }, { timeout: 130_000 });`,
    says: [cut("the second", 6.5, 2)],
  },
  "the default limit around a default wait, and more than the difference spent before it (#874)": {
    steps: `await step("a step", async () => { await passes(20); await built("shop", building); });`,
    says: [cut("shop's deployment to end", 7.5, 1), BECAME],
  },
  "a wait whose asking has no answer when the step is over": {
    steps: `await onClock(() => step("a step", () => { held(); return until("an answer", () => new Promise(() => {})); }, { timeout: 20_000 }));`,
    says: [cut("an answer", 1)],
  },
  "a wait whose own time is over first, and whose asking still has no answer when the step is over (#1349)": {
    steps: `await step("a step", () => until("an answer", () => new Promise(() => {}), { timeout: 10_000 }), { timeout: 60_000 });`,
    says: [stillAsking("an answer", 0.5, 3)],
  },
  // The clock stands still, as it may to a timer that fired a moment early: only the timer says that the limit is over. And
  // a machine that holds the process before the wait begins changes nothing.
  "a wait that is caught, in a step that goes on past its limit": {
    steps: `const now = Date.now();
      Date.now = () => now;
      await step("a step", () => { held(); return until("it to have gone", () => false).catch(() => {}); }, { timeout: 2_000 });`,
    says: [/^\[one\] FAIL +a step: took longer than 0\.1 s; it to have gone: not within 0 s, when the step's 0\.1 s were over/],
  },
  "a wait that is caught, in a step that then says it cannot work here": {
    steps: `await onClock(() => step("a step", () => { held(); return until("it", () => false).catch(() => notHere("no containers")); }, { timeout: 20_000 }));`,
    says: [cut("it", 1)],
  },
  "a wait that its step's limit ended, and one after it that fails too": {
    steps: `await onClock(() => step("a step", async () => {
        held();
        try { await until("the first", () => false); } finally { await until("the second", () => false, { timeout: 1_000, every: 10 }); }
      }, { timeout: 20_000 }));`,
    says: [cut("the first", 1), /; the second: not within 0\.05 s \(/],
  },
  "a wait that its step's limit ended, and one after it that hangs": {
    steps: `await onClock(() => step("a step", () => { held(); return until("the first", () => false).catch(() => until("the second", () => false)); }, { timeout: 20_000 }));`,
    says: [cut("the first", 1)],
  },
  // As billing.mjs has it: what a step puts back when it failed is waited for as long as ever.
  "a wait that cleans up when the limit is over": {
    steps: `let cleaned;
      const clean = new Promise((yes) => { cleaned = yes; });
      await onClock(async () => {
        await step("a step", async () => {
          held();
          try { await until("the first", () => false); } finally { await until("the cleanup", after(1), { every: 10 }); cleaned(); }
        }, { timeout: 20_000 });
        await step("the cleanup", () => clean);
      });`,
    says: [cut("the first", 1), /^\[one\] ok +the cleanup \(/m],
  },
  "a hang in something that is no wait": {
    steps: `await step("a step", () => new Promise(() => {}), { timeout: 20_000 });`,
    says: [/^\[one\] FAIL +a step: took longer than 1 s \((1\.[7-9]|[2-9]\.\d|\d\d+\.\d) s\)$/],
  },
  "a wait that runs out before its step does": {
    steps: `await step("a step", () => until("the page", () => false, { timeout: 10_000 }));`,
    says: [/^\[one\] FAIL +a step: the page: not within 0\.5 s \(/],
  },
  "a wait that comes true": {
    steps: `await step("a step", () => until("the page", after(15)));`,
    says: [/^\[one\] ok +a step \(/],
  },
  // As meanwhile.mjs has it: what is begun in one step is what the steps after it look at.
  "a wait that a step begins and leaves to the next has its own time, not that step's": {
    steps: `let came;
      await onClock(async () => {
        await step("a step", () => { held(); came = until("the cron", after(40)); came.catch(() => {}); }, { timeout: 20_000 });
        await step("the next", () => came);
      });`,
    says: [/^\[one\] ok +a step \(.*\n\[one\] ok +the next \([^\n]*$/],
  },
};
test("a step ends no sooner than the wait inside it has said what it waited for", { concurrency: true }, async (t) => {
  await Promise.all(Object.entries(CASES).map(([name, { steps, says }]) => t.test(name, async () => {
    const said = (await ended(steps)).join("\n");
    for (const wanted of says) typeof wanted === "function" ? wanted(said) : assert.match(said, wanted);
  })));
});
