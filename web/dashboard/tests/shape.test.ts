// What a browser keeps goes with the shape of the answers, and with nothing else that is deployed (scripts/shape.mjs).

import assert from "node:assert/strict";
import { appendFileSync, cpSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { shapeOf } from "../scripts/shape.mjs";

test("the shape is another once a file that says it is changed or added, and the same whatever else is", (t) => {
  const sdk = mkdtempSync(join(tmpdir(), "weft-shape-"));
  t.after(() => rmSync(sdk, { recursive: true }));
  cpSync(fileURLToPath(new URL("../../sdk/src", import.meta.url)), sdk, { recursive: true });
  let shape = shapeOf(sdk);
  assert.match(shape, /^[0-9a-f]{16}$/);
  for (const name of ["client.ts", "operations.ts", "types.test.ts"]) {
    appendFileSync(join(sdk, name), "\n// changed\n");
    assert.equal(shapeOf(sdk), shape, name);
  }
  const say = (name: string, change: () => void) => {
    change();
    assert.notEqual(shapeOf(sdk), shape, name);
    shape = shapeOf(sdk);
  };
  for (const name of ["types.ts", "server-types.ts"])
    say(name, () => appendFileSync(join(sdk, name), "\n// changed\n"));
  say("a new one", () => writeFileSync(join(sdk, "made-up-types.ts"), "export interface MadeUp {}\n"));
});
