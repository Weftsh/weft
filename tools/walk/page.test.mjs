// The page the night's run shows of a walk: what failed, what no longer has to be marked, what was not walked, and
// that a walk that never began says so.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

const here = import.meta.dirname;
/** What page.mjs says of a walk whose areas said `areas`, and whose own output was `log`; `ended` adds what run.sh ends with. */
function page({ areas = {}, log = "", ended = true }) {
  const out = fs.mkdtempSync(path.join(os.tmpdir(), "weft-page-"));
  if (Object.keys(areas).length) fs.mkdirSync(path.join(out, "said"));
  for (const [area, said] of Object.entries(areas)) fs.writeFileSync(path.join(out, `said/${area}.txt`), said);
  if (ended) log += spawnSync("node", [path.join(here, "summary.mjs"), out, "61"], { encoding: "utf8" }).stdout;
  fs.writeFileSync(path.join(out, "log"), log);
  const ran = spawnSync("node", [path.join(here, "page.mjs"), out, path.join(out, "log")], { encoding: "utf8" });
  fs.rmSync(out, { recursive: true, force: true });
  return { code: ran.status, said: ran.stdout + ran.stderr };
}
const FAILED = "[shop] FAIL     its *logs* are read: wanted 200, got <b>502</b> (3.2 s)\n";
const OTHERS =
  "[shop] ok       it answers (0.1 s)\n" +
  "[shop] ok-now   it is quick: known broken on main (#12), and it works here (0.1 s)\n" +
  "[shop] known    it is quiet: known broken on main: #13 [it is loud] (0.1 s)\n" +
  "[shop] not-here it takes a year: not run here: it takes a year (0.0 s)\n" +
  "[shop] finished in 4 s\n";

test("a page has the counts, what failed, the marks that can go and what was not walked, in that order", () => {
  const { code, said } = page({ areas: { shop: FAILED + OTHERS } });
  assert.equal(code, 1, said);
  const wanted = [
    "5 steps in 61 s: 1 ok, 1 FAIL, 1 known broken on main, 1 known broken that now work, 1 not run here",
    "## Failed",
    "- **shop**: its \\*logs\\* are read: wanted 200, got \\<b\\>502\\</b\\>",
    "## Works now: its `known` mark can go",
    "- **shop**: it is quick",
    "## Not run on this machine",
    "- **shop**: it takes a year: not run here: it takes a year",
  ];
  const at = wanted.map((line) => said.indexOf(line));
  assert.ok(at.every((one, i) => one > (at[i - 1] ?? -1)), `${JSON.stringify(at)}\n${said}`);
  assert.doesNotMatch(said, /it answers|it is quiet/, "a step that went as it should, or is known, needs nobody");
});

test("a mark that can go, a known fault and a step not walked fail nothing, and a heading with nothing under it is left out", () => {
  const { code, said } = page({ areas: { shop: OTHERS } });
  assert.equal(code, 0, said);
  assert.doesNotMatch(said, /## Failed/);
});

test("an area that ended early is among what failed", () => {
  const { code, said } = page({ areas: { shop: OTHERS, env: "[env] FAIL     the area ended early (1): SyntaxError\n" } });
  assert.equal(code, 1, said);
  assert.match(said, /## Failed\n\n- \*\*env\*\*: the area ended early \\?\(1\\?\): SyntaxError\n/);
});

test("a walk that never started says that, and the last of why", () => {
  const log = `${Array.from({ length: 60 }, (_, i) => `line ${i}`).join("\n")}\nnothing walked: the dashboard did not build\n`;
  const { code, said } = page({ log, ended: false });
  assert.equal(code, 2, said);
  assert.match(said, /The walk could not start/);
  assert.match(said, /\n    line 59\n    nothing walked: the dashboard did not build\n/);
  assert.doesNotMatch(said, /line 9\n|line 20\n|## /, "the last lines alone, and no list of nothing");
});

test("one stopped on its way says so, with what had failed by then", () => {
  const { code, said } = page({ areas: { shop: FAILED }, log: "  10s  first wave done\n", ended: false });
  assert.equal(code, 1, said);
  assert.match(said, /The walk was stopped before it ended[^]*first wave done[^]*## Failed\n\n- \*\*shop\*\*/);
});
