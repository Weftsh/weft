// Runs scenarios of the dashboard many times, each time on new control planes and stand-ins, and says in how many runs
// each failed: `node tests/again.mjs deployments.feature:49`, the line of `Scenario:` or of a row of `Examples`. For
// whoever writes or mends one and wants to know whether it holds. `playwright test --repeat-each` repeats on one set of
// stand-ins and one control plane that bills, where each run finds what the last one left, and sound scenarios fail.
// Each run here is a `playwright test` of its own, one after the other, on the ports of `WEFT_TEST_SHARD`
// (playwright.config.ts). It needs what `pnpm test` needs: `cargo build -p weft-control-plane` and `pnpm build`.

import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { asked, counted, FEATURES, picked, said, scenariosOf } from "./again-pick.mjs";

const dashboard = join(dirname(fileURLToPath(import.meta.url)), "..");
const program = (/** @type {string} */ name) => join(dashboard, "node_modules", ".bin", name);
/** What a scenario may take in all, not 30 seconds: this is also used on a loaded machine. Each look at the page keeps
 * its own five seconds, which are what a race runs into. */
const SCENARIO_MS = 120_000;
/** How long Playwright has to end what it started, before it is ended for it. It takes a fifth of a second. */
const GRACE_MS = 15_000;
/** How much of what a program prints is kept, in characters. */
const KEPT = 10_000;

/** Starts a program in a process group of its own, so that Ctrl-C reaches it only through `stop`, once: Playwright ends
 * its stand-ins at the first and dies without ending them at a second. `stop` ends it and all it started.
 * @param {string} command
 * @param {string[]} args
 * @param {Record<string, string>} env
 * @param {number} grace */
export function start(command, args, env, grace = GRACE_MS) {
  const child = spawn(command, args, {
    cwd: dashboard,
    env: { ...process.env, ...env },
    stdio: ["ignore", "pipe", "pipe"],
    detached: true,
  });
  let output = "";
  for (const stream of [child.stdout, child.stderr]) {
    stream.setEncoding("utf8").on("data", (text) => (output = (output + text).slice(-KEPT)));
  }
  /** @type {NodeJS.Timeout | undefined} */
  let late;
  /** @type {Promise<{ code: number | null, output: string }>} */
  const ended = new Promise((resolve, reject) => {
    child.on("error", reject);
    child.on("close", (code) => {
      clearTimeout(late);
      resolve({ code, output });
    });
  });
  const stop = () => {
    if (late || child.pid === undefined || child.exitCode !== null || child.signalCode !== null) return;
    const { pid } = child;
    late = setTimeout(() => family(pid).forEach((one) => signal(one, "SIGKILL")), grace);
    signal(pid, "SIGINT");
  };
  return { ended, stop, printed: () => output };
}

/** @param {number} pid
 * @param {NodeJS.Signals} name */
function signal(pid, name) {
  try {
    process.kill(pid, name);
  } catch (why) {
    // It ended by itself in the meantime.
    if (/** @type {NodeJS.ErrnoException} */ (why).code !== "ESRCH") throw why;
  }
}

/** `pid` and every process below it, whichever group each is in.
 * @param {number} pid */
function family(pid) {
  const all = execFileSync("ps", ["-A", "-o", "pid=,ppid="], { encoding: "utf8" })
    .trim()
    .split("\n")
    .map((line) => line.trim().split(/\s+/).map(Number));
  const found = [pid];
  for (const parent of found) found.push(...all.flatMap(([one, of]) => (of === parent && one ? [one] : [])));
  return found;
}

/** @param {string} path */
function reportIn(path) {
  try {
    return JSON.parse(readFileSync(path, "utf8"));
  } catch {
    // Playwright wrote none, or not all of it: `counted` takes that as a run with no result.
    return undefined;
  }
}

/** @param {string[]} args
 * @returns {Promise<number>} the code to exit with */
async function main(args) {
  const { places, runs, seconds, json } = asked(args);
  // Every run's keys, mail and browser profile are written here, and taken away at the end.
  const dir = mkdtempSync(join(tmpdir(), "weft-again-"));
  /** @type {ReturnType<typeof start> | undefined} */
  let running;
  /** @type {string | undefined} */
  let stopped;
  let interrupted = false;
  const stop = (/** @type {string} */ why) => {
    stopped ??= why;
    running?.stop();
  };
  for (const name of /** @type {const} */ (["SIGINT", "SIGTERM", "SIGHUP"])) {
    process.on(name, () => {
      interrupted = true;
      stop(`it was interrupted (${name})`);
    });
  }
  try {
    running = start(program("bddgen"), [], { TMPDIR: dir });
    const made = await running.ended;
    if (interrupted) return 130;
    if (made.code !== 0) throw new Error(`bddgen failed:\n${made.output}`);
    const scenarios = picked(
      places,
      new Map(
        readdirSync(join(dashboard, "../..", FEATURES))
          .filter(isFeature)
          .map(read),
      ),
    );

    const over = setTimeout(() => stop(`the ${seconds} seconds were over`), seconds * 1000);
    const results = [];
    let trouble;
    while (results.length < runs && !stopped && !trouble) {
      const began = Date.now();
      const file = join(dir, `run-${results.length + 1}.json`);
      const which = scenarios.map(({ spec }) => `.features-gen/${spec}`);
      running = start(program("playwright"), ["test", "--reporter=json", `--timeout=${SCENARIO_MS}`, ...which], {
        PLAYWRIGHT_JSON_OUTPUT_FILE: file,
        TMPDIR: dir,
      });
      const run = await running.ended;
      const one = counted(reportIn(file), scenarios, { ...run, cut: stopped !== undefined });
      results.push(one.results);
      trouble = one.trouble;
      const failed = one.results.filter((result) => result?.failed).length;
      const how = trouble ? "no result" : failed > 0 ? `${failed} failed` : stopped ? "cut off" : "passed";
      console.log(`run ${results.length} of ${runs}: ${how} (${((Date.now() - began) / 1000).toFixed(1)} s)`);
    }
    clearTimeout(over);
    const { text, ...rest } = said(scenarios, results, { runs, seconds, stopped, trouble });
    // `cargo xtask shake --dashboard` takes the file, and says it in its own words.
    if (json) writeFileSync(json, `${JSON.stringify(rest, null, 2)}\n`);
    else console.log(text);
    if (rest.passed) return interrupted ? 130 : 0;
    return 1;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** @param {string} name */
function isFeature(name) {
  return name.endsWith(".feature");
}

/** @param {string} name
 * @returns {[string, ReturnType<typeof scenariosOf>]} */
function read(name) {
  const feature = readFileSync(join(dashboard, "../..", FEATURES, name), "utf8");
  return [name, scenariosOf(name, feature, readFileSync(join(dashboard, ".features-gen", `${name}.spec.js`), "utf8"))];
}

if (process.argv[1] && basename(process.argv[1]) === "again.mjs") {
  try {
    process.exitCode = await main(process.argv.slice(2));
  } catch (why) {
    console.error(why instanceof Error ? why.message : why);
    process.exitCode = 1;
  }
}
