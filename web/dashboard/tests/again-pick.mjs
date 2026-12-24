// What tests/again.mjs decides without running anything: which scenarios are asked for, what a run of them said, and
// what is said of all the runs.

import { posix } from "node:path";
import { parseArgs, stripVTControlCharacters } from "node:util";

export const FEATURES = "specs/features/dashboard";
const USAGE = "node tests/again.mjs <file>:<line>... [--runs 10] [--seconds 180] [--json <file>]";
/** How much of what a run printed is shown when it has no result, in lines. */
const TAIL = 8;

/** @typedef {{ text: string, file: string, line: number }} Place */
/** @typedef {{ file: string, line: number, name: string, spec: string }} Scenario */
/** @typedef {{ failed: boolean, words?: string }} Result */

/** What the command line asks for.
 * @param {string[]} args */
export function asked(args) {
  const text = /** @type {const} */ ({ type: "string" });
  const { values, positionals } = parseArgs({
    args,
    allowPositionals: true,
    options: { runs: text, seconds: text, json: text },
  });
  if (positionals.length === 0) throw new Error(USAGE);
  const many = (/** @type {"runs" | "seconds"} */ name, /** @type {number} */ usual) => {
    const value = values[name] ?? String(usual);
    if (!/^[1-9]\d*$/.test(value)) throw new Error(`--${name} is ${value}, not a whole number from 1`);
    return Number(value);
  };
  return { places: positionals.map(place), runs: many("runs", 10), seconds: many("seconds", 180), json: values.json };
}

/** @param {string} text
 * @returns {Place} */
function place(text) {
  const [, path, line] = /^(.+\.feature):([1-9]\d*)$/.exec(text) ?? [];
  if (!path || !line) throw new Error(`${text} is not one like deployments.feature:49`);
  const { dir, base } = posix.parse(posix.normalize(path));
  if (dir !== "" && dir !== FEATURES) throw new Error(`${text} is not in ${FEATURES}, whose scenarios this runs`);
  return { text, file: base, line: Number(line) };
}

/** The scenarios of `file`, from its text and from the spec that `bddgen` made of it.
 * @param {string} file
 * @param {string} feature
 * @param {string} spec
 * @returns {Scenario[]} */
export function scenariosOf(file, feature, spec) {
  const lines = feature.split("\n");
  const data = spec.split("// bdd-data-start\n")[1]?.split("]; // bdd-data-end")[0];
  if (data === undefined) throw new Error(`the spec of ${file} does not say where its scenarios stand`);
  /** @type {{ pwTestLine: number, pickleLine: number }[]} */
  const stand = JSON.parse(`[${data.trim().replace(/,$/, "")}]`);
  return stand.map(({ pwTestLine, pickleLine }) => ({
    file: `${FEATURES}/${file}`,
    line: pickleLine,
    name: nameAt(lines, pickleLine),
    spec: `${file}.spec.js:${pwTestLine}`,
  }));
}

/** A scenario's name; a row of `Examples` has its outline's, and the row.
 * @param {string[]} lines
 * @param {number} line */
function nameAt(lines, line) {
  const named = (/** @type {string | undefined} */ text) =>
    /^\s*(?:Scenario|Example|Scenario Outline|Scenario Template):\s*(.*?)\s*$/.exec(text ?? "")?.[1];
  const own = named(lines[line - 1]);
  if (own !== undefined) return own;
  const outline = lines.slice(0, line - 1).findLast((text) => named(text) !== undefined);
  return `${named(outline)} ${lines[line - 1]?.trim().replace(/\s+/g, " ")}`;
}

/** The scenarios at `places`, each once; refuses every place where none stands.
 * @param {Place[]} places
 * @param {Map<string, Scenario[]>} known by the name of their file */
export function picked(places, known) {
  /** @type {Set<Scenario>} */
  const found = new Set();
  const refused = [];
  for (const { text, file, line } of places) {
    const scenarios = known.get(file);
    const scenario = scenarios?.find((one) => one.line === line);
    if (scenario) found.add(scenario);
    else {
      const instead = scenarios
        ? `${file} has them at ${scenarios.map((one) => one.line).join(", ")}`
        : `${FEATURES} has no ${file}`;
      refused.push(`no scenario stands at ${text} (${instead})`);
    }
  }
  if (refused.length > 0) throw new Error(refused.join("\n"));
  return [...found];
}

/** What one run said of each scenario, in their order: nothing of one that was cut off. `trouble` is why a run that was
 * left to end has no full result.
 * @param {any} report Playwright's JSON report, if it wrote one
 * @param {Scenario[]} scenarios
 * @param {{ cut: boolean, code: number | null, output: string }} run
 * @returns {{ results: (Result | undefined)[], trouble?: string }} */
export function counted(report, scenarios, { cut, code, output }) {
  const specs = specsOf(report);
  const results = scenarios.map(({ spec }) => resultOf(specs.find((one) => `${one.file}:${one.line}` === spec)));
  if (cut) return { results };
  const why = (report?.errors ?? []).map((/** @type {{ message: string }} */ error) => plain(error.message));
  if (why.length === 0) {
    const without = scenarios.filter((_, i) => !results[i]).map(shortly);
    if (without.length > 0) why.push(`Playwright ended with ${code} and no result for ${without.join(", ")}`);
    else if (code !== 0 && !results.some((result) => result?.failed)) why.push(`Playwright ended with ${code}`);
  }
  if (why.length === 0) return { results };
  const last = plain(output)
    .split("\n")
    .filter((line) => line.trim() !== "" && !why.includes(line.trim()));
  return { results, trouble: [...why, ...last.slice(-TAIL)].join("\n") };
}

/** @param {any} suite
 * @returns {any[]} */
function specsOf(suite) {
  return [...(suite?.specs ?? []), ...(suite?.suites ?? []).flatMap(specsOf)];
}

/** @param {any} spec
 * @returns {Result | undefined} */
function resultOf(spec) {
  const result = spec?.tests[0]?.results.at(-1);
  if (result?.status === "passed") return { failed: false };
  if (result?.status !== "failed" && result?.status !== "timedOut") return undefined;
  const step = result.steps?.find((/** @type {{ error?: object }} */ one) => one.error)?.title;
  return { failed: true, words: [step, plain(result.error?.message ?? result.status)].filter(Boolean).join("\n") };
}

/** What is said of all the runs, for a person (`text`) and for a program (the rest).
 * @param {Scenario[]} scenarios
 * @param {(Result | undefined)[][]} results of each run, those of the scenarios in their order
 * @param {{ runs: number, seconds: number, stopped?: string, trouble?: string }} ended */
export function said(scenarios, results, { runs, seconds, stopped, trouble }) {
  const each = scenarios.map(({ file, line, name }, i) => {
    const whole = results.flatMap((run) => run[i] ?? []);
    const failed = whole.filter((result) => result.failed);
    return { file, line, name, runs: whole.length, failed: failed.length, first: failed[0]?.words };
  });
  const lines = each.flatMap((one) => [
    `${shortly(one)} ${one.name}: ${one.runs === 0 ? "no whole run" : `failed in ${one.failed} of ${one.runs} runs`}`,
    ...(one.first?.split("\n").map((line) => `  ${line}`.trimEnd()) ?? []),
  ]);
  if (stopped) lines.push(`Stopped before ${runs} runs: ${stopped}`);
  if (trouble) lines.push("A run ended without its result, so this fails:", trouble);
  const passed = !trouble && each.every((one) => one.runs > 0 && one.failed === 0);
  return { passed, asked: { runs, seconds }, stopped, trouble, scenarios: each, text: lines.join("\n") };
}

/** @param {{ file: string, line: number }} scenario */
function shortly({ file, line }) {
  return `${posix.basename(file)}:${line}`;
}

/** @param {string} text */
function plain(text) {
  return stripVTControlCharacters(text).trim();
}
