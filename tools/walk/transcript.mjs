// The transcript of an area: what was sent and what came back, step by step (raw, and with what changes from run to run
// normalised), each step's result, and the checks a step makes.
import { AsyncLocalStorage } from "node:async_hooks";
import fs from "node:fs";
import { OUT, PATIENCE, SCRATCH } from "./stack.mjs";
import { normalise } from "./normalise.mjs";

export class NotHere extends Error {}
/** This step cannot work in this sandbox, for a reason a person can read. */
export const notHere = (why) => {
  throw new NotHere(why);
};
export class Failed extends Error {}
export function check(held, why) {
  if (!held) throw new Failed(why);
}
/** What is too long for the step's line is cut there, and whole in the transcript: `step` writes it down. */
export function equal(got, wanted, what) {
  const [a, b] = [String(JSON.stringify(got)), String(JSON.stringify(wanted))];
  if (a === b) return;
  const cut = a.length > 400;
  const failed = new Failed(`${what}: wanted ${b}, got ${a.slice(0, 400)}${cut ? `... (whole in raw/${state.name}.txt)` : ""}`);
  if (cut) failed.whole = `${what}, whole: ${JSON.stringify(got, null, 1)}`;
  throw failed;
}
export function includes(text, wanted, what = "the answer") {
  const said = typeof text === "string" ? text : JSON.stringify(text);
  if (wanted instanceof RegExp ? !wanted.test(said) : !said.includes(wanted)) {
    throw new Failed(`${what} does not hold ${wanted}: ${said.slice(0, 500)}`);
  }
}
export function lacks(text, unwanted, what = "the answer") {
  const said = typeof text === "string" ? text : JSON.stringify(text);
  if (unwanted instanceof RegExp ? unwanted.test(said) : said.includes(unwanted)) {
    throw new Failed(`${what} holds ${unwanted}: ${said.slice(0, 500)}`);
  }
}

const state = { name: "", raw: [], results: [] };
/**
 * The area's results so far, whole at every moment: it may end before its end. `told`, `guarded` (a guarded step has begun)
 * and each step's own `guarded` say what of it verdict.mjs may tell, and `ended` that it came to its end.
 */
function save(ended = false) {
  const file = `${OUT}/results/${state.name}.json`;
  const { name: area, told, guarded, started, results } = state;
  fs.writeFileSync(`${file}.new`, JSON.stringify({ area, told, guarded, ended, took: Date.now() - started, results }, null, 1));
  fs.renameSync(`${file}.new`, file);
}
const flush = () => {
  const raw = state.raw.join("\n") + "\n";
  fs.writeFileSync(`${OUT}/raw/${state.name}.txt`, raw);
  fs.writeFileSync(`${OUT}/norm/${state.name}.txt`, normalise(raw));
};
export function write(text) {
  if (hush.getStore()) return;
  (aside.getStore() ?? state.raw).push(String(text).replace(/\n$/, ""));
}
const aside = new AsyncLocalStorage();
const hush = new AsyncLocalStorage();
/** Runs every one of `fns` at once, and writes down what each sent and got in their order, not in the order they end. */
export async function together(fns) {
  const written = fns.map(() => []);
  const answers = await Promise.all(fns.map((fn, i) => aside.run(written[i], fn)));
  for (const lines of written) state.raw.push(...lines);
  return answers;
}
/**
 * Runs `fn` writing nothing down: for asking again and again, whose number of asks differs from run to run. What runs
 * beside it is written down all the same.
 */
export const quietly = async (fn) => hush.run(true, fn);
/**
 * Starts an area: its transcript, and its line in the summary. `told`: what its steps say may be read by anybody, but for
 * those that are `guarded`. Without it their names alone are told (docs/e2e.md, "The walk").
 */
export function area(name, title, { told = false } = {}) {
  Object.assign(state, { name, told, guarded: false });
  fs.mkdirSync(`${OUT}/raw`, { recursive: true });
  fs.mkdirSync(`${OUT}/norm`, { recursive: true });
  fs.mkdirSync(`${OUT}/shots`, { recursive: true });
  fs.mkdirSync(`${OUT}/results`, { recursive: true });
  fs.mkdirSync(SCRATCH, { recursive: true });
  state.raw = [`# ${title}`];
  state.started = Date.now();
  save();
}
const record = (how, what, why, took, guarded) => {
  const line = `${how.padEnd(8)} ${what}${why ? `: ${why}` : ""}`;
  state.results.push({ area: state.name, how, what, why: why ?? "", took, guarded });
  state.raw.push(`-> ${line}`);
  console.log(`[${state.name}] ${line} (${(took / 1000).toFixed(1)} s)`);
  flush();
  save();
};
/**
 * The step that runs, for the waits in it (`until`): `by` is when its limit is over and `past` whether it is, `waits` ends
 * each wait that is on at that moment, `said` is what the first of those was for, and `over` that the step has ended. A wait
 * that it only begins, for a later step to look at, outlives it.
 */
export const within = new AsyncLocalStorage();
const oneLine = (text) => text.replace(/\s*\n\s*/g, " | ");
/** How long after its limit a step is ended all the same: `built` asks in that time what became of its deployment. */
const GRACE = 15_000;
/**
 * One step: what it checks in plain words, and what does it. `known`: broken on main already, with why; the step
 * still runs, and says so if it now works. `guarded`: it is about who may read, reach or do something, or what must stay
 * hidden, and its name alone is told of it.
 */
export async function step(what, fn, { known, timeout = 150_000, guarded = false, ...unknown } = {}) {
  // A mark misspelt would have what it guards told.
  if (Object.keys(unknown).length) throw new Error(`a step takes no ${Object.keys(unknown)}`);
  if (guarded) state.guarded = true;
  save();
  state.raw.push("", `== ${what}`);
  const from = Date.now();
  timeout *= PATIENCE;
  let ran = false;
  // A timer may fire a moment before its time by the clock, and a busy process looks at its timers late: so both are asked.
  const past = () => ran || Date.now() > its.by;
  const its = { by: from + timeout, limit: timeout, past, waits: new Set(), said: undefined, over: false };
  const late = () => new Failed(`took longer than ${timeout / 1000} s${its.said ? `; ${its.said}` : ""}`);
  const limit = setTimeout(() => {
    ran = true;
    for (const end of its.waits) end();
  }, timeout);
  let last;
  const hangs = new Promise((_, no) => {
    last = setTimeout(() => no(late()), timeout + GRACE * PATIENCE);
  });
  try {
    const answer = await Promise.race([within.run(its, fn), hangs]);
    // The time after its limit is for saying why, not for going on.
    if (past()) throw late();
    record(known ? "ok-now" : "ok", what, known ? `known broken on main (${known}), and it works here` : "", Date.now() - from, guarded);
    return answer;
  } catch (thrown) {
    // What cannot be done here is found out in time: after its limit a step has failed, whatever it says then.
    const error = thrown instanceof NotHere && past() ? late() : thrown;
    if (error?.whole) write(error.whole);
    if (error instanceof NotHere) record("not-here", what, `not run here: ${error.message}`, Date.now() - from, guarded);
    else {
      const text = error instanceof Failed ? error.message : (error.stack ?? String(error));
      // What failed after the limit, in a `finally` for one, does not take the place of what the step had waited for.
      const first = its.said && !oneLine(text).includes(oneLine(its.said)) ? `${its.said}; ` : "";
      const why = `${first}${text}`.split("\n").slice(0, 6).join(" | ");
      if (known) record("known", what, `known broken on main: ${known} [${why}]`, Date.now() - from, guarded);
      else record("FAIL", what, why, Date.now() - from, guarded);
    }
    return undefined;
  } finally {
    its.over = true;
    clearTimeout(limit);
    clearTimeout(last);
  }
}
export function done() {
  flush();
  save(true);
  console.log(`[${state.name}] finished in ${((Date.now() - state.started) / 1000).toFixed(0)} s`);
  process.exit(0);
}
process.on("unhandledRejection", (error) => {
  // A step that ran out of time may reject later: it is already written down.
  console.log(`[${state.name}] (later) ${String(error).slice(0, 300)}`);
});

