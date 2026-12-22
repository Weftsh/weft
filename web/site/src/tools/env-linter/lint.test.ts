import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { ENV_EXAMPLE, lintEnv } from "./lint.ts";

describe("lintEnv", () => {
  it("flags duplicates, short session secrets, unquoted spaces and emits weft commands", () => {
    const result = lintEnv(ENV_EXAMPLE, "shop");
    assert.ok(result.issues.some((i) => i.message.includes("Duplicate key")));
    assert.ok(result.issues.some((i) => i.key === "SESSION_SECRET" && i.severity === "error"));
    assert.ok(result.issues.some((i) => i.message.includes("spaces or #")));
    assert.ok(result.weft_commands.some((c) => c.includes("weft env set PORT=3000 --project shop")));
    assert.equal(result.summary.keys, 8); // includes the duplicate key line
  });

  it("detects leaked key shapes and weak placeholders", () => {
    // Split so the repo secret scan does not treat this fixture as a committed credential.
    const aws = ["AK", "IA", "0000000000FAKE01"].join("");
    const result = lintEnv(`AWS_KEY=${aws}\nAPP_PASSWORD=password\n`);
    assert.ok(result.issues.some((i) => /AWS access key/.test(i.message)));
    assert.ok(result.issues.some((i) => /Weak placeholder/.test(i.message)));
  });

  it("accepts a clean minimal file", () => {
    const result = lintEnv("NODE_ENV=production\nPORT=8080\nSESSION_SECRET=abcdefghijklmnopqrstuvwxyz012345\n");
    assert.equal(result.summary.errors, 0);
    assert.ok(result.summary.infos >= 1);
  });
});
