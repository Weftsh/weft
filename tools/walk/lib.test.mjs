// What an area shares never works in the checkout when the step that makes its folder failed.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";

test("writes and commits nothing where a step that failed left no folder", async () => {
  const out = fs.mkdtempSync(path.join(os.tmpdir(), "walk-lib-"));
  const was = process.cwd();
  process.env.WALK_OUT = path.join(out, "walk");
  process.env.WEFT_E2E = path.join(out, "e2e");
  const { commit, put } = await import("./lib.mjs");
  fs.mkdirSync(path.join(out, "checkout"));
  process.chdir(path.join(out, "checkout"));
  try {
    let folder;
    assert.throws(() => put(folder, { "server.js": "x" }), /no folder to work in/);
    await assert.rejects(commit(folder, "v2"), /no folder to work in/);
    assert.deepEqual(fs.readdirSync("."), []);
  } finally {
    process.chdir(was);
    fs.rmSync(out, { recursive: true, force: true });
  }
});
