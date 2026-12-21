import assert from "node:assert/strict";
import { test } from "node:test";

import { repoParts } from "./repo-parts.ts";

test("repoParts splits owner/name so the name can sit on its own line", () => {
  assert.deepEqual(repoParts("admin-remix/mes-admin"), { owner: "admin-remix", name: "mes-admin" });
  assert.deepEqual(repoParts("admin-remix/mes-qwik-lander"), {
    owner: "admin-remix",
    name: "mes-qwik-lander",
  });
});

test("repoParts keeps a bare name when there is no owner", () => {
  assert.deepEqual(repoParts("notes"), { owner: "", name: "notes" });
});
