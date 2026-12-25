// What a page just loaded puts off until what was kept is on the screen, and that nothing is put off for good.

import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";

let frames: (() => void)[] = [];
let modules = 0;
Object.assign(globalThis, { requestAnimationFrame: (frame: () => void) => frames.push(frame) });
/** The module as a page just loaded has it. */
async function page() {
  modules += 1;
  const painted = (await import(`./painted.ts?page=${modules}`)) as typeof import("./painted.ts");
  const called: string[] = [];
  const ask = (what: string) => painted.oncePainted(async () => called.push(what));
  return { ...painted, called, ask };
}
/** Lets all go on that waits for no timer: the tests below hold the clock, so a busy machine moves none of it. */
const goOn = () => new Promise((done) => setImmediate(done));

beforeEach(() => {
  frames = [];
});

test("where nothing kept is drawn, nothing waits", async () => {
  const { ask, called } = await page();
  void ask("a read");
  assert.deepEqual(called, ["a read"]);
});

test("what is asked while the kept answers are drawn waits for their frame, in order, and nothing after it does", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { paints, ask, called } = await page();
  paints(() => undefined);
  const both = Promise.all([ask("a read"), ask("code")]);
  await goOn();
  assert.deepEqual(called, [], "before the frame");
  for (const frame of frames) frame();
  await goOn();
  assert.deepEqual(called, [], "in the frame's callback, which is before it is painted");
  t.mock.timers.tick(1);
  await both;
  assert.deepEqual(called, ["a read", "code"]);
  await goOn();
  void ask("another");
  assert.equal(called.length, 3);
});

test("a tab nobody looks at has no frame, and reads all the same", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { paints, ask, called } = await page();
  paints(() => undefined);
  const read = ask("a read");
  t.mock.timers.tick(99);
  await goOn();
  assert.deepEqual([called, frames.length], [[], 1]);
  t.mock.timers.tick(1);
  await read;
  assert.deepEqual(called, ["a read"]);
});
