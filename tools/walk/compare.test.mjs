// Two walks compared: what differs is said, and a step one of the two machines could not run is no difference.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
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
