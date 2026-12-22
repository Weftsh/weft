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
export function equal(got, wanted, what) {
  const [a, b] = [JSON.stringify(got), JSON.stringify(wanted)];
  if (a !== b) throw new Failed(`${what}: wanted ${b}, got ${String(a).slice(0, 400)}`);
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

const state = { name: "", raw: [], quiet: 0, results: [] };
const flush = () => {
  const raw = state.raw.join("\n") + "\n";
  fs.writeFileSync(`${OUT}/raw/${state.name}.txt`, raw);
  fs.writeFileSync(`${OUT}/norm/${state.name}.txt`, normalise(raw));
};
export function write(text) {
  if (state.quiet) return;
  (aside.getStore() ?? state.raw).push(String(text).replace(/\n$/, ""));
}
const aside = new AsyncLocalStorage();
/** Runs every one of `fns` at once, and writes down what each sent and got in their order, not in the order they end. */
export async function together(fns) {
  const written = fns.map(() => []);
  const answers = await Promise.all(fns.map((fn, i) => aside.run(written[i], fn)));
  for (const lines of written) state.raw.push(...lines);
  return answers;
}
/** Runs `fn` writing nothing down: for asking again and again, whose number of asks differs from run to run. */
export async function quietly(fn) {
  state.quiet += 1;
  try {
    return await fn();
  } finally {
    state.quiet -= 1;
  }
}
/** Starts an area: its transcript, and its line in the summary. */
export function area(name, title) {
  state.name = name;
  fs.mkdirSync(`${OUT}/raw`, { recursive: true });
  fs.mkdirSync(`${OUT}/norm`, { recursive: true });
  fs.mkdirSync(`${OUT}/shots`, { recursive: true });
  fs.mkdirSync(SCRATCH, { recursive: true });
  state.raw = [`# ${title}`];
  state.started = Date.now();
}
const record = (how, what, why, took) => {
  const line = `${how.padEnd(8)} ${what}${why ? `: ${why}` : ""}`;
  state.results.push({ area: state.name, how, what, why: why ?? "", took });
  state.raw.push(`-> ${line}`);
  console.log(`[${state.name}] ${line} (${(took / 1000).toFixed(1)} s)`);
  flush();
};
/**
 * One step: what it checks in plain words, and what does it. `known`: broken on main already, with why; the step
 * still runs, and says so if it now works.
 */
export async function step(what, fn, { known, timeout = 150_000 } = {}) {
  state.raw.push("", `== ${what}`);
  state.quiet = 0;
  const from = Date.now();
  timeout *= PATIENCE;
  let timer;
  const late = new Promise((_, no) => {
    timer = setTimeout(() => no(new Failed(`took longer than ${timeout / 1000} s`)), timeout);
  });
  try {
    const answer = await Promise.race([fn(), late]);
    state.quiet = 0;
    record(known ? "ok-now" : "ok", what, known ? `known broken on main (${known}), and it works here` : "", Date.now() - from);
    return answer;
  } catch (error) {
    state.quiet = 0;
    if (error instanceof NotHere) record("not-here", what, `not run here: ${error.message}`, Date.now() - from);
    else {
      const why = (error instanceof Failed ? error.message : (error.stack ?? String(error))).split("\n").slice(0, 6).join(" | ");
      if (known) record("known", what, `known broken on main: ${known} [${why}]`, Date.now() - from);
      else record("FAIL", what, why, Date.now() - from);
    }
    return undefined;
  } finally {
    clearTimeout(timer);
  }
}
export function done() {
  flush();
  const took = Date.now() - state.started;
  fs.mkdirSync(`${OUT}/results`, { recursive: true });
  fs.writeFileSync(`${OUT}/results/${state.name}.json`, JSON.stringify({ area: state.name, took, results: state.results }, null, 1));
  console.log(`[${state.name}] finished in ${(took / 1000).toFixed(0)} s`);
  process.exit(0);
}
process.on("unhandledRejection", (error) => {
  // A step that ran out of time may reject later: it is already written down.
  console.log(`[${state.name}] (later) ${String(error).slice(0, 300)}`);
});

