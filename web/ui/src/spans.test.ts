import assert from "node:assert/strict";
import { test } from "node:test";

import { spans } from "./spans.ts";

const code = (text: string) => ({ text, code: true });
const plain = (text: string) => ({ text, code: false });

test("draws what the API wrote between backticks as code", () => {
  assert.deepEqual(spans("`9LIVES` is not a variable name"), [code("9LIVES"), plain(" is not a variable name")]);
  assert.deepEqual(spans("ask a member to add you with `weft members add monalisa`"), [
    plain("ask a member to add you with "),
    code("weft members add monalisa"),
  ]);
  assert.deepEqual(spans("run `a` then `b`."), [plain("run "), code("a"), plain(" then "), code("b"), plain(".")]);
});

test("keeps a time together, as the API tells a person one", () => {
  assert.deepEqual(spans("made from 2026-12-24 22:42 UTC. Until then, `weft access allow`"), [
    plain("made from "),
    { text: "2026-12-24 22:42 UTC", code: false, time: true },
    plain(". Until then, "),
    code("weft access allow"),
  ]);
  assert.deepEqual(spans("`2026-12-24 22:42 UTC`"), [code("2026-12-24 22:42 UTC")], "code is as it was written");
  assert.deepEqual(spans("on 2026-12-24"), [plain("on 2026-12-24")]);
});

test("leaves text without backticks whole", () => {
  assert.deepEqual(spans("No variables yet."), [plain("No variables yet.")]);
  assert.deepEqual(spans(""), []);
});

test("keeps a backtick nobody closed as it was", () => {
  assert.deepEqual(spans("a `b` c `d"), [plain("a "), code("b"), plain(" c "), plain("`d")]);
  assert.deepEqual(spans("it's a ` alone"), [plain("it's a "), plain("` alone")]);
});
