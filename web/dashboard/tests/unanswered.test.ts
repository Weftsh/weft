// What the log says of answers that are written out here: whether a real page answers in time depends on what else runs.
// The real ones are in browser/unanswered.test.ts.

import assert from "node:assert/strict";
import { test } from "node:test";

import { standing } from "./unanswered.ts";

const BROWSER = "browser: answers Browser.getVersion in 3 ms";
const STAND = ["renderer 12 chrome: waits in futex_do_wait, called from chrome+0x3c2e172", "browser 7 chrome: runs"];

test("where the threads stand is in the log when a page or the browser does not answer, or it is asked for", () => {
  const lines = STAND.map((at) => `threads: ${at}`);
  assert.deepEqual(standing([BROWSER, "page /hung: answers Runtime.evaluate in 1917 ms"], STAND), []);
  assert.deepEqual(standing([BROWSER], STAND, true), lines);
  assert.deepEqual(standing([BROWSER, "page /hung: no answer to Runtime.evaluate within 1000 ms"], STAND), lines);
  const browser = "browser: no answer to Browser.getVersion within 1000 ms";
  assert.deepEqual(standing([browser, "page: not asked, as only the browser can pass it on"], STAND), lines);
});
