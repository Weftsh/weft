// Which reads the page has its own answer to (answered.ts).

import assert from "node:assert/strict";
import { test } from "node:test";

import { answered, reads, whenAnswered } from "./answered.ts";

test("a read that nobody on the page makes is never answered", () => {
  assert.equal(answered("env.list"), false);
});

test("a read is answered once its part has its own answer, and not after the part is gone", () => {
  const waiting = reads("env.list", false);
  assert.equal(answered("env.list"), false);
  waiting();
  const has = reads("env.list", true);
  assert.equal(answered("env.list"), true);
  assert.equal(answered("clouds.list"), false, "another read's answer says nothing of this one");
  has();
  assert.equal(answered("env.list"), false);
});

test("while one of two parts still draws what was kept, the read is not answered", () => {
  const gone = [reads("projects.get", true), reads("projects.get", false)];
  assert.equal(answered("projects.get"), false);
  gone.pop()?.();
  assert.equal(answered("projects.get"), true);
  gone.pop()?.();
});

test("who waits is told as a part comes and goes, until it stops waiting", () => {
  let times = 0;
  const stop = whenAnswered(() => (times += 1));
  reads("env.list", true)();
  assert.equal(times, 2);
  stop();
  reads("env.list", true)();
  assert.equal(times, 2);
});
