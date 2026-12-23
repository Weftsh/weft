import assert from "node:assert/strict";
import { test } from "node:test";

import { call, ROUTES } from "./index.ts";

// A browser's session is refused what these answer or start (decision 0042), so a page that sends one must not compile.
// `pnpm typecheck` runs over this file: an `@ts-expect-error` that finds no error is one itself.
export const sends = [
  // @ts-expect-error a token outlives the session that would make it
  () => call("tokens.create", { name: "claude", project: "shop" }),
  // @ts-expect-error a command reads the variables it runs with
  () => call("runs.create", { name: "shop", command: "env" }),
  // @ts-expect-error a project's variables, whole
  () => call("env.pull", { name: "shop", environment: "production" }),
  // @ts-expect-error GitHub confirms who adds a member first
  () => call("members.add", { login: "monalisa" }),
  () => call("tokens.list", {}),
];

test("no page has a route to what a session is refused", () => {
  const refused = ["tokens.create", "runs.create", "env.pull", "members.add"];
  assert.deepEqual(
    refused.filter((id) => id in ROUTES),
    [],
  );
  assert.ok("tokens.list" in ROUTES && "tokens.revoke" in ROUTES && "runs.get" in ROUTES && "members.list" in ROUTES);
});
