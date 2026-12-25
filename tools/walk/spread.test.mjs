// Which runner walks which area: every one once, the longest first, and no runner that brings the end no nearer.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { spread, timesIn } from "./spread.mjs";

/** What a night kept of areas that took this long, each in two steps. */
const night = (took) => Object.entries(took).flatMap(([area, seconds]) => [
  `ok       ${area.padEnd(10)} it took 900 s once  ${seconds - 0.5} s`, `known    ${area.padEnd(10)} it answers: no (9 s)  0.5 s`,
]).join("\n");
const at = (took, most, areas = Object.keys(took)) => spread(areas, timesIn(night(took)), most);

test("one area takes one runner, and none takes none", () => {
  assert.deepEqual(at({ shop: 60 }, 4), [["shop"]]);
  assert.deepEqual(at({ shop: 60 }, 4, []), []);
});

test("of more areas than runners the longest are placed first, each where there is least so far", () => {
  assert.deepEqual(at({ a: 10, b: 50, c: 40, d: 30, e: 20 }, 2), [["b", "e", "a"], ["c", "d"]]);
});

test("one area longer than all others together takes a runner, and the others share one", () => {
  assert.deepEqual(at({ a: 10, long: 100, b: 20, c: 30 }, 4), [["long"], ["c", "b", "a"]]);
});

test("an area without a time counts as the longest there is, chosen or not", () => {
  const took = { a: 10, b: 20, long: 90 };
  assert.deepEqual(at(took, 4, ["a", "b", "new"]), [["new"], ["b", "a"]]);
  // As long as `long`, so two of them never share a runner while there is another.
  assert.deepEqual(at(took, 2, ["new", "newer", "a"]), [["new", "a"], ["newer"]]);
  assert.deepEqual(timesIn("ok       a          it never said how long  ? s\n"), {});
});

test("with no times at all every area counts alike", () => {
  assert.deepEqual(spread(["a", "b", "c", "d", "e"], {}, 4), [["a", "d"], ["b", "e"], ["c"]]);
});

test("every area is walked exactly once whatever the times say, by the fewest runners that end as early as the most would", () => {
  const load = (part, took) => part.reduce((sum, area) => sum + Math.round(took[area] * 10), 0);
  const end = (parts, took) => Math.max(...parts.map((part) => load(part, took)));
  let seed = 526;
  const next = (below) => (seed = (seed * 48271) % 2147483647) % below;
  for (let round = 0; round < 300; round++) {
    const took = Object.fromEntries(Array.from({ length: 1 + next(12) }, (_, i) => [`area${i}`, 1 + next(3000) / 10]));
    const areas = Object.keys(took);
    const most = 1 + next(6);
    const parts = spread(areas, took, most);
    assert.deepEqual(parts.flat().sort(), [...areas].sort());
    assert.ok(parts.length <= most && parts.every((part) => part.length));
    assert.deepEqual(spread([...areas].reverse(), took, most), parts, "the same areas in another order");
    for (let fewer = 1; fewer < parts.length; fewer++) assert.ok(end(spread(areas, took, fewer), took) > end(parts, took));
  }
});

test("as a command it prints a line of areas for each runner, and takes a file that is not there for no times", (t) => {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "weft-spread-"));
  t.after(() => fs.rmSync(folder, { recursive: true, force: true }));
  const file = path.join(folder, "steps.txt");
  const run = (...args) => spawnSync("node", [path.join(import.meta.dirname, "spread.mjs"), ...args], { encoding: "utf8" });
  assert.equal(run(file, "4", "b", "a").stdout, '["a","b"]\n');
  fs.writeFileSync(file, night({ a: 10, b: 20, c: 90 }));
  const { stdout, stderr } = run(file, "4", "a", "b", "c", "a");
  assert.equal(stdout, '["c","b a"]\n');
  assert.match(stderr, /runner 1: c \(90 s\)\nrunner 2: b \(20 s\), a \(10 s\)\n/);
  assert.equal(run(file, "4").stdout, "[]\n");
  for (const most of ["0", "x", ""]) assert.equal(run(file, most, "a").status, 2, most);
});
