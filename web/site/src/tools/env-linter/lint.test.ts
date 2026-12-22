import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { ENV_EXAMPLE, lintEnv } from "./lint.ts";

describe("lintEnv", () => {
  it("flags duplicates, short session secrets, unquoted spaces and emits weft commands", () => {
    const result = lintEnv(ENV_EXAMPLE, "shop");
    assert.ok(result.issues.some((i) => i.message.includes("Duplicate key")));
    assert.ok(result.issues.some((i) => i.key === "SESSION_SECRET" && i.severity === "error"));
    assert.ok(result.issues.some((i) => i.message.includes("spaces or #")));
    assert.ok(result.weft_commands.some((c) => c === "weft env set shop PORT 3000"));
    assert.ok(result.weft_commands.every((c) => /^weft env set shop [A-Za-z_][A-Za-z0-9_]* /.test(c)));
    assert.ok(!result.weft_commands.some((c) => c.includes("--project")));
    assert.equal(result.summary.keys, 8); // includes the duplicate key line
  });

  it("uses <project> placeholder when no project name is given", () => {
    const result = lintEnv("PORT=3000\n");
    assert.equal(result.weft_commands[0], "weft env set '<project>' PORT 3000");
  });

  it("warns when NODE_ENV=production appears before test-like values", () => {
    const result = lintEnv("NODE_ENV=production\nSTRIPE_SECRET_KEY=sk_test_replace_me\n");
    assert.ok(result.issues.some((i) => /Production env with test-like values/.test(i.message)));
  });

  it("detects leaked key shapes and weak placeholders", () => {
    // Split so the repo secret scan does not treat this fixture as a committed credential.
    const aws = ["AK", "IA", "0000000000FAKE01"].join("");
    const result = lintEnv(`AWS_KEY=${aws}\nAPP_PASSWORD=password\n`);
    assert.ok(result.issues.some((i) => /AWS access key/.test(i.message)));
    assert.ok(result.issues.some((i) => /Weak placeholder/.test(i.message)));
  });

  it("gives no command for a key with no value, which `weft env set` refuses, and says so", () => {
    const result = lintEnv('SENTRY_DSN=\nQUOTED=""\nMODE=live\n', "shop");
    assert.deepEqual(result.weft_commands, ["weft env set shop MODE live"]);
    for (const key of ["SENTRY_DSN", "QUOTED"]) {
      assert.ok(result.issues.some((i) => i.key === key && i.severity === "warning" && /no value/.test(i.message)));
    }
  });

  it("accepts a clean minimal file", () => {
    const result = lintEnv("NODE_ENV=production\nPORT=8080\nSESSION_SECRET=abcdefghijklmnopqrstuvwxyz012345\n");
    assert.equal(result.summary.errors, 0);
    assert.ok(result.summary.infos >= 1);
  });
});
