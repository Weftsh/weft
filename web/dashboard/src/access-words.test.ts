import assert from "node:assert/strict";
import { test } from "node:test";

import { bypassTokens, previewsOpenTo, production, shareLinks } from "./access-words.ts";

test("previews say who they let in, in words, leaving share links to their own row", () => {
  assert.deepEqual(previewsOpenTo(["team-members", "share-links", "org:acme"]), [
    "Your team's members",
    "Everyone in the GitHub organisation acme",
  ]);
});

test("a policy that names nobody says only bypass tokens open its previews", () => {
  assert.deepEqual(previewsOpenTo([]), ["Nobody but bypass tokens"]);
  assert.deepEqual(previewsOpenTo(["share-links"]), ["Nobody but bypass tokens"]);
});

test("production says what the CLI says", () => {
  assert.equal(production(false), "Production is public.");
  assert.equal(production(true), "Production asks for sign-in too, and lets in the same people.");
});

test("share links and bypass tokens say how they stand in one line", () => {
  assert.match(shareLinks(false), /^Off: nobody without GitHub/);
  assert.match(shareLinks(true), /^On: /);
  assert.match(bypassTokens(0), /^None yet\./);
  assert.match(bypassTokens(1), /^One opens /);
  assert.match(bypassTokens(3), /^3 open /);
});
