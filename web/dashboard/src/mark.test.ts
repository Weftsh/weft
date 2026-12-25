import assert from "node:assert/strict";
import { test } from "node:test";

import { drawByMark, markIn, markNow } from "./mark.ts";

test("finds the mark among the other cookies, by the name it has on this kind of page", () => {
  assert.equal(markIn("a=1; weft_mark=m1; b=2", false), "m1");
  assert.equal(markIn("a=1; __Host-weft_mark=m2", true), "m2");
});

test("takes no other cookie for the mark", () => {
  assert.equal(markIn("weft_mark=anyone-can-set-this", true), undefined);
  assert.equal(markIn("__Host-weft_mark=m2", false), undefined);
  assert.equal(markIn("not_weft_mark=m1", false), undefined);
});

test("a mark that was cleared, or never set, is none", () => {
  assert.equal(markIn("weft_mark=", false), undefined);
  assert.equal(markIn("", false), undefined);
  assert.equal(markNow(), undefined, "no browser, no mark");
});

test("a page just loaded is drawn by whether there is a mark, not by what it says", () => {
  const drawn: boolean[] = [];
  for (const cookie of ["weft_mark=m1", "a=1"]) {
    Object.assign(globalThis, { document: { cookie }, location: { protocol: "http:" } });
    drawByMark((marked) => drawn.push(marked));
  }
  assert.deepEqual(drawn, [true, false]);
});
