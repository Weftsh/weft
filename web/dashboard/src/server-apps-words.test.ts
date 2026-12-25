import assert from "node:assert/strict";
import { test } from "node:test";

import { fits, inStates } from "./server-apps-words.ts";

test("a server says only the states its apps are in", () => {
  assert.equal(inStates({ running: 1, frozen: 2 }), "1 running, 2 frozen");
  assert.equal(inStates({ running: 2, stopped: 1 }), "2 running, 1 stopped for filling the disk");
  assert.equal(inStates({ idle: 1, waking: 1 }), "1 idle, 1 waking");
  assert.equal(inStates({}), "");
});

test("a server says how many more fit, or that none do, as `weft servers list` does", () => {
  assert.equal(fits({ productions: 3, previews: 7 }), "room for 3 more productions or 7 more projects' previews");
  assert.equal(fits({ productions: 1, previews: 3 }), "room for 1 more production or 3 more projects' previews");
  assert.equal(fits({ productions: 0, previews: 1 }), "room for 1 more project's previews, and no production");
  assert.equal(fits({ productions: 2, previews: 0 }), "room for 2 more productions");
  assert.equal(fits({ productions: 0, previews: 0 }), "full: new apps wait for another server");
});
