import assert from "node:assert/strict";
import { test } from "node:test";

import type { Network } from "@weft/sdk";

import { holds, inNetworks, previews } from "./network-words.ts";

const network = (name: string, ...projects: string[]): Network => ({
  name,
  projects,
  previews_reach_production: false,
});

test("says what a network holds, as `weft networks show` does", () => {
  assert.equal(holds(network("shop")), "shop holds no projects.");
  assert.equal(holds(network("shop", "front")), "shop holds front alone: add another for it to reach.");
  assert.equal(
    holds(network("shop", "api", "back", "front")),
    "shop holds api, back and front: each reaches the others at http://<project>.internal.",
  );
});

test("says what a preview with no partner of its branch reaches, as the CLI does", () => {
  assert.equal(previews(false), "Previews reach only the same branch's previews.");
  assert.equal(previews(true), "Previews reach the same branch's previews, and production where a project has none.");
});

test("names a project's networks and who it reaches through them, never claiming two networks join", () => {
  assert.equal(inNetworks("back", []), "In no network: no other project reaches it at http://back.internal.");
  assert.equal(
    inNetworks("back", [network("shop", "back", "front"), network("other", "x", "y")]),
    "In shop, with front: they reach each other at http://<project>.internal.",
  );
  assert.equal(
    inNetworks("back", [network("shop", "api", "back", "front")]),
    "In shop, with api and front: each reaches the others at http://<project>.internal.",
  );
  assert.equal(
    inNetworks("back", [network("shop", "back")]),
    "In shop, alone: put another project in it for them to reach each other.",
  );
  // front and admin are in different networks with back: they do not reach each other, so nothing says they do.
  assert.equal(
    inNetworks("back", [network("admin-net", "admin", "back"), network("shop", "back", "front")]),
    "In admin-net, with admin; in shop, with front: it reaches each of them, and they reach it, at " +
      "http://<project>.internal.",
  );
});
