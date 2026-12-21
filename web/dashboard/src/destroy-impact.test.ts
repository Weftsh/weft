import assert from "node:assert/strict";
import { test } from "node:test";

import type { Cloud, Edge, Server } from "@weft/sdk";

import {
  destroyBilling,
  destroyConsequence,
  destroyInfra,
  edgeRole,
  hostedApps,
  hostedStates,
  serversLeft,
  soleApps,
} from "./destroy-impact.ts";

const server = (id: string, apps?: readonly string[], states?: Server["states"]): Server => ({
  id,
  agent_version: "0.0.0",
  status: "online",
  first_seen: 0,
  last_seen: 0,
  reserved_mb: 0,
  ...(apps ? { apps } : {}),
  ...(states ? { states } : {}),
});

test("hosted apps mark those with no other server as sole", () => {
  const a = server("srv_a", ["shop", "shop previews", "docs"]);
  const b = server("srv_b", ["shop"]);
  const hosted = hostedApps(a, [a, b]);
  assert.deepEqual(hosted, [
    { name: "shop", sole: false },
    { name: "shop previews", sole: true },
    { name: "docs", sole: true },
  ]);
  assert.deepEqual(soleApps(hosted), ["shop previews", "docs"]);
});

test("hosted states reuse the row's running/frozen words", () => {
  assert.equal(hostedStates({ running: 1, frozen: 2 }), "1 running, 2 frozen");
  assert.equal(hostedStates(undefined), "");
});

test("edge role names the holder and standby", () => {
  const edge: Edge = {
    cloud: "hetzner",
    address: "203.0.113.9",
    holder: "srv_a",
    standby: "srv_b",
    since: 1,
  };
  assert.deepEqual(edgeRole(edge, "srv_a"), { role: "holder", address: "203.0.113.9" });
  assert.deepEqual(edgeRole(edge, "srv_b"), { role: "standby", address: "203.0.113.9" });
  assert.deepEqual(edgeRole(edge, "srv_c"), { role: "none" });
  assert.deepEqual(edgeRole({ ...edge, ending: 2 }, "srv_a"), { role: "none" });
});

test("destroy infra says the cloud VM goes and names an edge holder", () => {
  const lines = destroyInfra("hetzner", { role: "holder", address: "203.0.113.9" });
  assert.match(lines[0] ?? "", /permanently deletes the cloud VM/);
  assert.match(lines[1] ?? "", /holds the team's edge address 203\.0\.113\.9/);
});

test("destroy billing counts servers left in the cloud account", () => {
  const cloud: Cloud = {
    provider: "hetzner",
    region: "nbg1",
    max_servers: 2,
    servers: ["srv_a", "srv_b"],
    scaling: "off",
    headroom: "room",
    most_a_month: "€9.02",
    price_cents: 451,
    currency: "EUR",
  };
  assert.deepEqual(serversLeft(cloud, "srv_a"), { before: 2, after: 1 });
  assert.equal(
    destroyBilling(cloud, "srv_a"),
    "hetzner goes from 2 to 1 servers Weft made. At most €9.02 at the current limit.",
  );
});

test("destroy consequence keeps the short agent-facing sentence", () => {
  assert.match(destroyConsequence("hetzner"), /hetzner deletes the server/);
  assert.match(destroyConsequence("hetzner"), /cannot be undone/);
});
