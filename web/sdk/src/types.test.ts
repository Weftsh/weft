import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";

// The API leaves a field out of its answer when it is empty or absent (serde's `skip_serializing_if`), and a page
// that reads it as always there breaks on the answers that lack it: the dashboard's install crashed so, reading a
// server's `warnings` after an install that had none. Every such field is optional in the SDK's types, by the same
// name as the contract's struct.

const CONTRACTS = new URL("../../../crates/contracts/src/", import.meta.url);
// Every file of types, read from the folder so one added later is held too (env-types.ts and metrics-types.ts were
// once left out of a list written by hand).
const SDK = new URL("./", import.meta.url);
const TYPES = readdirSync(SDK)
  .filter((name) => name === "types.ts" || name.endsWith("-types.ts"))
  .map((file) => new URL(file, SDK));

/** Each struct in the contract, with the fields the API may leave out. */
function leftOutWhenEmpty(): Map<string, string[]> {
  const structs = new Map<string, string[]>();
  for (const file of readdirSync(CONTRACTS).filter((name) => name.endsWith(".rs"))) {
    const source = readFileSync(new URL(file, CONTRACTS), "utf8");
    for (const [, name = "", body = ""] of source.matchAll(/pub struct (\w+) \{([\s\S]*?)\n\}/g)) {
      const skipped: string[] = [];
      let skipping = false;
      for (const line of body.split("\n").map((l) => l.trim())) {
        if (line.startsWith("#[")) skipping ||= line.includes("skip_serializing_if");
        else if (line.startsWith("pub ")) {
          const field = /^pub (\w+):/.exec(line)?.[1];
          if (skipping && field) skipped.push(field);
          skipping = false;
        }
      }
      structs.set(name, skipped);
    }
  }
  return structs;
}

/** Each interface in the SDK's types, by the contract struct it stands for (the one its comment names first, else
 * its own name), with whether each field is optional. */
function interfaces(): Map<string, Map<string, boolean>> {
  const found = new Map<string, Map<string, boolean>>();
  for (const file of TYPES) {
    const source = readFileSync(file, "utf8");
    const declared = /(?:\/\*\* `(\w+)`(?:(?!\*\/)[\s\S])*\*\/\n)?export interface (\w+)[^{]*\{([\s\S]*?)\n\}/g;
    for (const [, struct, name = "", body = ""] of source.matchAll(declared)) {
      const fields = new Map<string, boolean>();
      for (const [, field = "", optional] of body.matchAll(/^\s*readonly (\w+)(\??):/gm))
        fields.set(field, optional === "?");
      found.set(struct ?? name, fields);
    }
  }
  return found;
}

test("every field the API leaves out when empty is optional in the SDK's types", () => {
  const structs = leftOutWhenEmpty();
  const typed = interfaces();
  const both = [...typed.keys()].filter((name) => structs.has(name));
  assert.ok(both.length > 20, `only ${both.length} of the SDK's types share a name with the contract's structs`);
  const required = both.flatMap((name) =>
    (structs.get(name) ?? [])
      .filter((field) => typed.get(name)?.get(field) === false)
      .map((field) => `${name}.${field}`),
  );
  assert.deepEqual(required, []);
});
