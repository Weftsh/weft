import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { COMPOSE_EXAMPLES, convertCompose } from "./convert.ts";
import { parseCompose } from "./parse.ts";

describe("parseCompose + convertCompose", () => {
  it("parses the node-api example into web, worker and data roles", () => {
    const parsed = parseCompose(COMPOSE_EXAMPLES["node-api"]!);
    assert.equal(parsed.services.length, 3);
    const result = convertCompose(parsed);
    assert.equal(result.project_name, "api");
    assert.ok(result.commands.some((c) => c.startsWith("weft projects create")));
    assert.ok(result.commands.some((c) => c.includes("weft env set DATABASE_URL=")));
    assert.ok(result.commands.some((c) => c.includes("weft env set PORT=3000")));
    const roles = Object.fromEntries(result.services.map((s) => [s.name, s.role]));
    assert.equal(roles.api, "web");
    assert.equal(roles.worker, "worker");
    assert.equal(roles.db, "data");
    assert.ok(result.notes.some((n) => /Lowest exposed host port/.test(n)));
    assert.match(result.platform_json_snippet, /"web"/);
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
