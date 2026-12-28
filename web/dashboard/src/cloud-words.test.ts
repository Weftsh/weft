import assert from "node:assert/strict";
import { test } from "node:test";

import { connected, headroom, limited, made, mayLeaveServers, money, providerName, scaled } from "./cloud-words.ts";

const hetzner = {
  provider: "hetzner",
  region: "fsn1",
  max_servers: 2,
  servers: [],
  scaling: "on",
  headroom: "room",
  price_cents: 451,
  currency: "EUR",
  most_a_month: "€9.02",
};

test("says each change to a cloud account as the CLI does", () => {
  assert.match(
    connected(hetzner),
    /^Connected hetzner in fsn1: Weft may run up to 2 servers there, about €9\.02 a month at most: €4\.51 each\./,
  );
  assert.equal(
    limited({ ...hetzner, max_servers: 1, most_a_month: "€4.51" }),
    "hetzner may now run 1 server, about €4.51 a month at most: €4.51 each.",
  );
  assert.match(scaled(hetzner), /^Autoscaling is on in hetzner:/);
  assert.match(scaled({ ...hetzner, scaling: "dry-run" }), /^Autoscaling in hetzner is a dry run:/);
  assert.match(scaled({ ...hetzner, scaling: "off" }), /^Autoscaling is off in hetzner:/);
});

// The control plane's words (`CloudError`), which crates/application/src/cloud_tokens_tests.rs holds to these.
test("offers to leave servers behind only where the token does not see them", () => {
  const says = (message: string, code = "conflict") => mayLeaveServers({ code, message });
  const unseen =
    "this token does not see srv_1, which Weft made in hetzner with the token before it: it opens another account or " +
    "project. Connect with a token of that one. Where they are gone from it, or yours to remove there, connect all the " +
    "same (`weft clouds connect --leave-servers`): Weft cannot remove them then";
  assert.equal(says(unseen), true);
  const wait =
    "hetzner has not said yet whether it made srv_1: try again in 6 min, when Weft asks hetzner what it holds";
  assert.equal(says(wait), false, "a machine still to come would be billed in the account left");
  assert.equal(says("hetzner runs 2 of Weft's servers: set at least 2, or remove servers first"), false);
  assert.equal(says("there is no region --leave-servers", "invalid_input"), false);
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

test("writes prices as the CLI does, and says when the provider named none", () => {
  assert.equal(money(2400, "USD"), "$24.00");
  assert.equal(money(5, "GBP"), "£0.05");
  assert.equal(money(699, "CHF"), "6.99 CHF");
  const unpriced = { ...hetzner, price_cents: undefined, currency: undefined, most_a_month: undefined };
  assert.equal(limited(unpriced), "hetzner may now run up to 2 servers; hetzner did not say what one costs a month.");
});

test("says the most a month that the control plane worked out, whatever a new server costs", () => {
  // One it runs is of a larger size, at €16.49: it is billed at that whatever the next one costs.
  assert.equal(
    limited({ ...hetzner, servers: ["srv_1"], most_a_month: "€21.00" }),
    "hetzner may now run up to 2 servers, about €21.00 a month at most: €4.51 for each new one.",
  );
  assert.equal(
    limited({ ...hetzner, servers: ["srv_1"], most_a_month: undefined }),
    "hetzner may now run up to 2 servers, €4.51 a month for each new one; what those it runs cost is not known.",
  );
});

test("says what happens next near and at the limit, and nothing with room to spare", () => {
  assert.equal(headroom(hetzner), undefined);
  assert.match(headroom({ ...hetzner, headroom: "near" }) ?? "", /^Near its limit: one more server/);
  assert.match(headroom({ ...hetzner, headroom: "at-limit" }) ?? "", /^At its limit: Weft adds no servers, and/);
  const stays = ["srv_3 has 88% of its memory free, and nothing can move there."];
  assert.equal(headroom({ ...hetzner, headroom: "at-limit", stays }), "At its limit: Weft adds no servers.");
});
