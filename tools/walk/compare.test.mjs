// Two walks compared: what differs is said, and a step one of the two machines could not run is no difference.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { comparable, steps } from "./compare.mjs";

const walk = (...all) => `# An area\n${all.map(([name, said, how = "ok"]) => `\n== ${name}\n${said}\n-> ${how.padEnd(8)} ${name}\n`).join("")}`;
test("a transcript is read as its steps", () => {
  assert.deepEqual(steps(walk(["one", "a"], ["two", "b", "not-here"])).steps.map((s) => [s.name, s.ran]), [["one", true], ["two", false]]);
});
test("a step that ran on one machine alone is left out of both, and named", () => {
  const pair = comparable(walk(["one", "a"], ["two", "b", "not-here"]), walk(["one", "a"], ["two", "c"]));
  assert.equal(pair.before, pair.after);
  assert.deepEqual(pair.skipped, ["two"]);
});
test("another answer, a step that fails, and a step only one of them has are differences", () => {
  for (const other of [walk(["one", "z"]), walk(["one", "a", "FAIL"]), walk(["one", "a"], ["two", "b", "not-here"])]) {
    const pair = comparable(walk(["one", "a"]), other);
    assert.notEqual(pair.before, pair.after);
  }
});
test("two folders that hold no walk are not the same: there was nothing to compare", () => {
  const { status, stdout } = spawnSync("node", [path.join(import.meta.dirname, "compare.mjs"), "/nonexist", "/nonexist2"], { encoding: "utf8" });
  assert.deepEqual([status, stdout], [1, "nothing to compare: no walk in /nonexist2\n"]);
});
/** What `program` with `args` answers, and prints on either output. */
const ran = (program, ...args) => { const { status, stdout, stderr } = spawnSync("node", [program, ...args], { encoding: "utf8" }); return [status, stdout + stderr]; };
test("started through a link, or from a folder with a space in its name, it compares as it does without", (t) => {
  const at = fs.mkdtempSync(path.join(os.tmpdir(), "weft-compare-"));
  t.after(() => fs.rmSync(at, { recursive: true, force: true }));
  fs.symlinkSync(import.meta.dirname, path.join(at, "link"));
  fs.mkdirSync(path.join(at, "a b"));
  fs.copyFileSync(path.join(import.meta.dirname, "compare.mjs"), path.join(at, "a b/compare.mjs"));
  for (const folder of ["link", "a b"]) {
    assert.deepEqual(ran(path.join(at, folder, "compare.mjs"), "/nonexist", "/nonexist2"), [1, "nothing to compare: no walk in /nonexist2\n"], folder);
  }
});
test("imported by another program, it neither runs nor throws, whatever that one was started with", () => {
  const code = `import(${JSON.stringify(new URL("./compare.mjs", import.meta.url).href)}).then((it) => console.log(typeof it.steps))`;
  for (const args of [[], ["/nonexist"], [os.tmpdir()]]) assert.deepEqual(ran("-e", code, ...args), [0, "function\n"], args.join());
});
