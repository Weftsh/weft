import assert from "node:assert/strict";
import { test } from "node:test";

import { connected, made, providerName, scaled } from "./cloud-words.ts";

const hetzner = { provider: "hetzner", region: "fsn1", max_servers: 2, servers: [], scaling: "on" };

test("says each change to a cloud account as the CLI does", () => {
  assert.match(connected(hetzner), /^Connected hetzner in fsn1: Weft may run up to 2 servers there\./);
  assert.match(scaled(hetzner), /^Autoscaling is on in hetzner:/);
  assert.match(scaled({ ...hetzner, scaling: "dry-run" }), /^Autoscaling in hetzner is a dry run:/);
  assert.match(scaled({ ...hetzner, scaling: "off" }), /^Autoscaling is off in hetzner:/);
});

test("says where a new server is, and leaves out an address the provider did not give", () => {
  const server = { id: "srv_1", provider: "hetzner", region: "fsn1", machine: "42" };
  assert.match(made({ ...server, ipv4: "203.0.113.1" }), /^Made srv_1 in hetzner fsn1 at 203\.0\.113\.1 \(42\)\./);
  assert.match(made(server), /^Made srv_1 in hetzner fsn1 \(42\)\./);
});

test("names a provider as it names itself, and one it does not know as written", () => {
  assert.equal(providerName("digitalocean"), "DigitalOcean");
  assert.equal(providerName("linode"), "linode");
});
