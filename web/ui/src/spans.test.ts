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

test("leaves text without backticks whole", () => {
  assert.deepEqual(spans("No variables yet."), [plain("No variables yet.")]);
  assert.deepEqual(spans(""), []);
});

test("keeps a backtick nobody closed as it was", () => {
  assert.deepEqual(spans("a `b` c `d"), [plain("a "), code("b"), plain(" c "), plain("`d")]);
  assert.deepEqual(spans("it's a ` alone"), [plain("it's a "), plain("` alone")]);
});
