// What `tools/walk.sh record` says of itself: that every area walked is recorded anew, or that one is not.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

/** `record` with `walks` in place of the walk itself, given the tree and where to keep it; one recording is there before. */
function record(walks) {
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
  const ran = spawnSync("bash", [path.join(at, "tools/walk.sh"), "record"], { encoding: "utf8", env });
  const shop = fs.readFileSync(path.join(walk, "recorded/shop.txt"), "utf8");
  fs.rmSync(at, { recursive: true, force: true });
  return { code: ran.status, shop, said: ran.stdout + ran.stderr };
}

test("an area whose every step went well is recorded", () => {
  const { code, shop, said } = record(`echo now > "$2/norm/shop.txt"; echo "[1] ok" > "$2/said/shop.txt"`);
  assert.deepEqual([code, shop], [0, "now\n"], said);
});

test("an area with a failed step is not, and that is said", () => {
  const { code, shop, said } = record(`echo now > "$2/norm/shop.txt"; echo "[1] FAIL" > "$2/said/shop.txt"; exit 1`);
  assert.deepEqual([code, shop], [1, "before\n"], said);
});

test("nor is one that ended before it wrote anything down", () => {
  const { code, shop, said } = record(`echo "FAIL the area ended early" > "$2/said/shop.txt"; exit 1`);
  assert.deepEqual([code, shop], [1, "before\n"], said);
});
