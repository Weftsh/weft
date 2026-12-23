// What `tools/walk.sh` says of itself: `record`, that every area walked is recorded anew, or that one is not; and a walk
// alone, that no step failed, that one did, or that it could not start.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

/** `tools/walk.sh <mode>` with `walks` in place of the walk itself, given the tree and where to keep it; one recording is there before. */
function walked(mode, walks) {
  const at = fs.mkdtempSync(path.join(os.tmpdir(), "weft-record-"));
  const walk = path.join(at, "tools/walk");
  fs.mkdirSync(path.join(walk, "recorded"), { recursive: true });
  fs.copyFileSync(path.join(import.meta.dirname, "../walk.sh"), path.join(at, "tools/walk.sh"));
  fs.copyFileSync(path.join(import.meta.dirname, "as-caller.sh"), path.join(walk, "as-caller.sh"));
  fs.writeFileSync(path.join(walk, "walked.sh"), ""); // It builds first and writes down last: walked.test.mjs.
  for (const tests of ["recorded", "shop"]) fs.writeFileSync(path.join(walk, `${tests}.test.mjs`), "");
  fs.writeFileSync(path.join(walk, "recorded/shop.txt"), "before\n");
  fs.writeFileSync(path.join(walk, "run.sh"), `#!/bin/bash\nmkdir -p "$2/norm" "$2/said"\n${walks}\n`, { mode: 0o755 });
  const { NODE_TEST_CONTEXT, WALK_ONLY, WALK_TREE, WALK_OUT, ...env } = process.env;
  const ran = spawnSync("bash", [path.join(at, "tools/walk.sh"), ...mode], { encoding: "utf8", env });
  const shop = fs.readFileSync(path.join(walk, "recorded/shop.txt"), "utf8");
  fs.rmSync(at, { recursive: true, force: true });
  return { code: ran.status, shop, said: ran.stdout + ran.stderr };
}

test("an area whose every step went well is recorded", () => {
  const { code, shop, said } = walked(["record"], `echo now > "$2/norm/shop.txt"; echo "[1] ok" > "$2/said/shop.txt"`);
  assert.deepEqual([code, shop], [0, "now\n"], said);
});

test("an area with a failed step is not, and that is said", () => {
  const { code, shop, said } = walked(["record"], `echo now > "$2/norm/shop.txt"; echo "[1] FAIL" > "$2/said/shop.txt"; exit 1`);
  assert.deepEqual([code, shop], [1, "before\n"], said);
});

test("nor is one that ended before it wrote anything down", () => {
  const { code, shop, said } = walked(["record"], `echo "FAIL the area ended early" > "$2/said/shop.txt"; exit 1`);
  assert.deepEqual([code, shop], [1, "before\n"], said);
});

test("a walk's verdict is its steps': what was recorded neither fails it nor is touched", () => {
  const answers = `echo otherwise > "$2/norm/shop.txt"; echo "[1] ok" > "$2/said/shop.txt"`;
  for (const mode of [[], ["steps"]]) {
    const { code, shop, said } = walked(mode, answers);
    assert.deepEqual([code, shop, said], [0, "before\n", ""]);
    assert.equal(walked(mode, `${answers}; exit 1`).code, 1, "a step that failed");
    assert.equal(walked(mode, "exit 2").code, 2, "a walk that could not start");
  }
});

const here = import.meta.dirname;
/** The real run.sh, asked for `only` of a tree with nothing built in it: it says what it lacks before it starts anything. */
function asked(only) {
  const at = fs.mkdtempSync(path.join(os.tmpdir(), "weft-asked-"));
  const ran = spawnSync("bash", [path.join(here, "run.sh"), at, path.join(at, "out")], { encoding: "utf8", env: { ...process.env, WALK_VIEW: "1", WALK_ONLY: only } });
  fs.rmSync(at, { recursive: true, force: true });
  return { code: ran.status, said: ran.stdout + ran.stderr };
}

test("an area there is none of is refused by its name, not passed over as if it had been walked", () => {
  for (const only of ["shpo", "shop shpo", "*"]) {
    const { code, said } = asked(only);
    assert.equal(code, 2, said);
    assert.match(said, new RegExp(`no area called ${only.split(" ").at(-1).replace("*", "\\*")}`));
    assert.match(said, /\bshop\b.*\bsignin\b/, "the areas there are");
  }
  assert.doesNotMatch(asked("shop signin").said, /no area/);
});

test("every area is walked in a wave", () => {
  const run = fs.readFileSync(path.join(here, "run.sh"), "utf8");
  const waves = [...run.matchAll(/^(?:FIRST|SECOND|LONG|LAST)="(.*)"$/gm)].flatMap((m) => m[1].split(" "));
  assert.deepEqual(waves.sort(), fs.readdirSync(path.join(here, "areas")).map((f) => f.replace(/\.mjs$/, "")).sort());
});

test("a walk of no step at all is no walk that went well", () => {
  const out = fs.mkdtempSync(path.join(os.tmpdir(), "weft-summary-"));
  const summed = (said) => {
    fs.mkdirSync(path.join(out, "said"), { recursive: true });
    fs.writeFileSync(path.join(out, "said/shop.txt"), said);
    return spawnSync("node", [path.join(here, "summary.mjs"), out, "1"], { encoding: "utf8" }).status;
  };
  assert.deepEqual([summed(""), summed("[1] ok a step (0.1 s)\n"), summed("[1] FAIL a step (0.1 s)\n")], [1, 0, 1]);
  fs.rmSync(out, { recursive: true, force: true });
});
