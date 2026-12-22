import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { COMPOSE_EXAMPLES, convertCompose, REPO_PLACEHOLDER, shellQuote } from "./convert.ts";
import { parseCompose } from "./parse.ts";

describe("parseCompose + convertCompose", () => {
  it("parses the node-api example into web, worker and data roles", () => {
    const parsed = parseCompose(COMPOSE_EXAMPLES["node-api"]!);
    assert.equal(parsed.services.length, 3);
    const result = convertCompose(parsed);
    assert.equal(result.project_name, "api");
    assert.ok(result.commands.some((c) => c.startsWith("weft projects create")));
    assert.ok(result.commands.some((c) => c.includes(`--repo ${REPO_PLACEHOLDER}`)));
    assert.ok(result.commands.some((c) => c.includes("weft env set api DATABASE_URL ")));
    assert.ok(result.commands.some((c) => c.includes("weft env set api PORT 3000")));
    assert.ok(result.commands.some((c) => c === "weft deploy api"));
    const roles = Object.fromEntries(result.services.map((s) => [s.name, s.role]));
    assert.equal(roles.api, "web");
    assert.equal(roles.worker, "worker");
    assert.equal(roles.db, "data");
    assert.ok(result.notes.some((n) => /Lowest exposed host port/.test(n)));
    assert.match(result.platform_json_snippet, /"web"/);
  });

  it("emits clap-compatible CLI: create --repo, env set project key value, deploy project", () => {
    const parsed = parseCompose(COMPOSE_EXAMPLES["node-api"]!);
    const result = convertCompose(parsed, "shop");
    assert.equal(result.commands[0], `weft projects create shop --repo ${REPO_PLACEHOLDER}`);
    assert.ok(result.commands.includes("weft env set shop PORT 3000"));
    assert.ok(result.commands.includes("weft env set shop NODE_ENV production"));
    assert.ok(result.commands.some((c) => /^weft env set shop DATABASE_URL /.test(c)));
    assert.equal(result.commands.at(-1), "weft deploy shop");
    // No KEY=VALUE / --project forms
    assert.ok(!result.commands.some((c) => /--project/.test(c)));
    assert.ok(!result.commands.some((c) => /weft env set \w+=/.test(c)));
  });

  it("dedupes shared env keys and skips data-container env", () => {
    const parsed = parseCompose(COMPOSE_EXAMPLES["node-api"]!);
    const result = convertCompose(parsed);
    const dbUrl = result.commands.filter((c) => c.includes("DATABASE_URL"));
    assert.equal(dbUrl.length, 1);
    assert.ok(!result.commands.some((c) => c.includes("POSTGRES_PASSWORD")));
  });

  it("gives no command for a variable with no value, which `weft env set` refuses, and says so", () => {
    const parsed = parseCompose(
      "services:\n  web:\n    build: .\n    environment:\n      SENTRY_DSN:\n      MODE: live\n",
    );
    const result = convertCompose(parsed, "shop");
    assert.ok(result.commands.includes("weft env set shop MODE live"));
    assert.ok(!result.commands.some((c) => c.includes("SENTRY_DSN")), result.commands.join("\n"));
    assert.ok(result.notes.some((n) => /SENTRY_DSN has no value/.test(n)));
  });

  it("shellQuote quotes empty values as ''", () => {
    assert.equal(shellQuote(""), "''");
    assert.equal(shellQuote("plain"), "plain");
    assert.equal(shellQuote("a b"), "'a b'");
  });

  it("handles flow-style ports and marks redis as data", () => {
    const parsed = parseCompose(COMPOSE_EXAMPLES["static-redis"]!);
    const result = convertCompose(parsed, "shop");
    assert.equal(result.project_name, "shop");
    assert.equal(result.services.find((s) => s.name === "cache")?.role, "data");
    assert.ok(result.services.find((s) => s.name === "web")?.ports.includes(8080));
  });

  it("warns when services is missing", () => {
    const parsed = parseCompose("version: '3'\n");
    assert.deepEqual(parsed.services, []);
    assert.ok(parsed.warnings[0]?.includes("No services"));
  });
});
