import assert from "node:assert/strict";
import { test } from "node:test";

import { autoscalerDid, clearClouds, unsaid, type Call, type Entry } from "./scenario-clouds.ts";

const BEGAN = 1_000;
const says = (what: string, at = BEGAN + 1): Entry => ({ at, by: "autoscaler", what, done: true });

/** A control plane with `servers` in one account. `between` happens once a server is retired, before it is destroyed. */
function controlPlane(servers: string[], between: (id: string, log: Entry[]) => void = () => {}) {
  const log: Entry[] = [];
  const call: Call = (method, path) => {
    if (method === "GET") return Promise.resolve(path === "/v1/activity" ? log : [{ provider: "hetzner", servers }]);
    const id = /^\/v1\/servers\/(.+)$/.exec(path)?.[1];
    if (id !== undefined) between(id, log);
    return Promise.resolve(null);
  };
  return { call, log };
}

// Issue 735: a pass of the autoscaler finishes any server it finds retired, and the scenario failed for it.
test("a pass that finishes the server a scenario's clean-up is removing does not fail the scenario", async () => {
  const pass = (id: string, log: Entry[]) => log.push(says(`destroyed ${id} in hetzner`));
  const { call } = controlPlane(["srv_between"], pass);
  await clearClouds(call);
  assert.deepEqual(await autoscalerDid(call, BEGAN), []);
});

test("nor the next scenario, when the pass writes so only once that one has begun", async () => {
  const { call, log } = controlPlane(["srv_late"]);
  await clearClouds(call);
  log.push(says("destroyed srv_late in hetzner", BEGAN + 500));
  assert.deepEqual(await autoscalerDid(call, BEGAN + 400), []);
});

test("whatever else the autoscaler did since the scenario began still fails it", async () => {
  const { call, log } = controlPlane(["srv_1"]);
  await clearClouds(call);
  const did = [
    says("added srv_1 in hetzner (1 of at most 2 servers)"),
    says("added srv_2 in hetzner (2 of at most 2 servers)"),
    says("draining srv_1, which runs no apps, to remove it"),
    says("destroyed srv_2 in hetzner"),
    says("destroyed srv_10 in hetzner"),
  ];
  const before = says("added srv_0 in hetzner (1 of at most 2 servers)", BEGAN - 1);
  const held = { ...says("would add a server in hetzner"), done: false };
  log.push(before, ...did, held, { ...says("added octocat"), by: "operator" });
  assert.deepEqual(await autoscalerDid(call, BEGAN), did);
});

test("a server whose cloud never said whether it made it is left with its account, as Weft removes neither yet", async () => {
  const asked: string[] = [];
  const call: Call = (method, path) => {
    asked.push(`${method} ${path}`);
    return Promise.resolve([
      { provider: "hetzner", servers: ["srv_lost"] },
      { provider: "vultr", servers: ["srv_sound"] },
    ]);
  };
  unsaid("srv_lost");
  await clearClouds(call);
  assert.deepEqual(asked, ["GET /v1/clouds", "DELETE /v1/servers/srv_sound", "DELETE /v1/clouds/vultr"]);
});
