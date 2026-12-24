import assert from "node:assert/strict";
import { test } from "node:test";

import { HANDS_OUT, type Outputs } from "@weft/sdk";

import { KEPT } from "./kept-list.ts";

test("only the operations looked at are kept", () => {
  assert.deepEqual(Object.keys(KEPT).sort(), [
    "auth.whoami",
    "clouds.list",
    "deployments.list",
    "domains.list",
    "edge.show",
    "env.list",
    "jobs.list",
    "networks.list",
    "projects.get",
    "projects.list",
    "servers.list",
    "storage.show",
    "uptime.get",
  ]);
});

test("no operation that hands out a secret is kept", () => {
  assert.ok(HANDS_OUT.length > 0);
  for (const id of HANDS_OUT) assert.ok(!Object.hasOwn(KEPT, id), `${id} hands out a secret`);
});

test("a server is kept without the commands that let Weft in and install it, and otherwise as it came", () => {
  const server = {
    id: "srv_1",
    agent_version: "-",
    status: "not installed",
    first_seen: 1,
    last_seen: 2,
    reserved_mb: 0,
  };
  const asked = { ...server, add_key: "echo ssh-ed25519 AAAA", install_command: "curl example.test | sh" };
  assert.deepEqual(KEPT["servers.list"]([asked, server]), [server, server]);
});

test("the bucket is kept without the id of its key, and otherwise as it came", () => {
  const bucket = { endpoint: "https://s3.test", region: "eu", bucket: "acme", prefix: "", connected_at: 1 };
  const degraded = [{ server: "srv_1", since: 1, for_seconds: 2, why: "refused" }];
  const answer: Outputs["storage.show"] = { bucket: { ...bucket, access_key_id: "key-id" }, degraded };
  assert.deepEqual(KEPT["storage.show"](answer), { bucket, degraded });
  assert.deepEqual(KEPT["storage.show"]({ bucket: null, degraded }), { bucket: null, degraded });
});
