// The recordings: nothing in them that reads as a secret, nothing of the machine that made them, and every call in them
// whole enough to send again.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import test from "node:test";
import { calls } from "./calls.mjs";
import { normalise } from "./normalise.mjs";

const RECORDED = new URL("./recorded/", import.meta.url);
const files = fs.existsSync(RECORDED) ? fs.readdirSync(RECORDED).filter((f) => f.endsWith(".txt")) : [];
const read = (file) => fs.readFileSync(new URL(file, RECORDED), "utf8");

/** How many bits a letter of `text` holds: words read about 3.5, what is made at random over 4.3 from 24 letters on. */
export function bits(text) {
  const counts = {};
  for (const letter of text) counts[letter] = (counts[letter] ?? 0) + 1;
  return -Object.values(counts).reduce((sum, n) => sum + (n / text.length) * Math.log2(n / text.length), 0);
}
/** What in `text` reads as made at random, whatever it is a secret of. */
export function random(text) {
  const found = [];
  for (const [word] of text.matchAll(/[A-Za-z0-9+_-]{22,}/g)) {
    // One letter over and over is a name a step made up.
    if (/^[0-9a-f]{24,}$/.test(word) && bits(word) > 1) found.push(word);
    else if (/\d/.test(word) && /[a-z]/.test(word) && /[A-Z]/.test(word) && bits(word) > 4.1) found.push(word);
  }
  return found;
}

test("a key made at random is told from words", () => {
  assert.equal(random("the key is xtRufgYSMIzaY06nLw-i4NsKLjHfO8Rtv_gpAVTlMmg here").length, 1);
  assert.equal(random(`id ${"0f1e2d3c4b5a69788796a5b4c3d2e1f0"}`).length, 1);
  assert.deepEqual(random("schibsted-grotesk-latin-400-normal WEFT_ROUTER_TLS_LISTEN x86_64-unknown-linux-musl WEFT_API_LIMIT"), []);
  assert.deepEqual(random(`/_weft/screenshots/${"a".repeat(32)}.png`), []);
});
for (const file of files) {
  test(`${file} holds nothing that reads as a secret, and nothing left to normalise`, () => {
    const text = read(file);
    assert.deepEqual(random(text), []);
    assert.equal(normalise(text), text);
  });
  test(`${file} says nothing of the machine that made it`, () => {
    const text = read(file);
    assert.doesNotMatch(text, /\/home\/|\/tmp\/claude|\/root\//);
    if (os.hostname().length > 5) assert.ok(!text.includes(os.hostname()), "it names this machine");
  });
  test(`every call in ${file} can be sent again`, () => {
    for (const call of calls(file.replace(/\.txt$/, ""), read(file))) {
      assert.ok(call.step, JSON.stringify(call));
      if (call.call === "http") assert.ok(call.method && /^https?:\/\/\S+$/.test(call.url) && call.status >= 100, JSON.stringify(call));
      else if (call.call === "mcp") assert.ok(call.tool && typeof call.arguments === "object", JSON.stringify(call));
      else assert.ok(call.command.trim() && call.exit !== undefined, JSON.stringify(call));
    }
  });
}
