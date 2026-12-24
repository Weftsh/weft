// Where the walk finds its own files, which it starts by path: machine.sh for one.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { pathToFileURL } from "node:url";

test("from a folder with a space in its name, the walk's own folder and its checkout are the ones on disk", async (t) => {
  const at = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "weft-stack-")));
  t.after(() => fs.rmSync(at, { recursive: true, force: true }));
  const walk = path.join(at, "a b/tools/walk");
  fs.mkdirSync(walk, { recursive: true });
  fs.copyFileSync(path.join(import.meta.dirname, "stack.mjs"), path.join(walk, "stack.mjs"));
  const given = process.env.WALK_TREE;
  delete process.env.WALK_TREE;
  t.after(() => { if (given !== undefined) process.env.WALK_TREE = given; });
  const { HERE, TREE } = await import(pathToFileURL(path.join(walk, "stack.mjs")).href);
  assert.deepEqual([HERE, TREE], [walk, path.join(at, "a b")]);
});
