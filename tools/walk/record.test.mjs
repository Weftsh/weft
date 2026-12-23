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
