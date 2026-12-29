import assert from "node:assert/strict";
import { test } from "node:test";

import { HANDS_OUT, type Deployment, type Outputs, type Project } from "@weft/sdk";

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

// What a failed build says ends with what its command printed, which may be anything (build_commands.rs).
const PRINTED = "`npm run build` exited with 1:\npassword=made-up-in-a-build";

// Every field there is, so that the types refuse a new one here until somebody has looked at what it may hold.
const quiet = {
  id: "rev_1",
  branch: "main",
  promoted_from: "rev_0",
  commit: "abc",
  commit_title: "Sell shoes",
  commit_body: "All of them",
  status: "failed",
  skipped: "ignoreCommand",
  warnings: ["vercel.json: not applied"],
  running: { site: { kind: "output" } },
  production: true,
  going_live: true,
  rolled_back: true,
  runs_as_production: true,
  url: "https://shop.test",
  created_at: 1,
  removed_at: 2,
  removed_by: "ada",
  goes_at: 3,
  waits: "no server is online",
  disk_writes: { files: 1, bytes: 2, places: ["data/"] },
  app: { state: "running", server: "srv_1" },
  runs_on: [{ server: "srv_1", runs_as: "home" }],
  switching: "srv_1",
  timeline: { kind: "deploy", title: "Deploy main", steps: [], started_at: 1, current_index: 0 },
} satisfies Partial<Deployment>;
const answered: Required<Deployment> = {
  ...quiet,
  error: PRINTED,
  smoke: { status: 200, millis: 3, note: `no screenshot: Chrome said \`${PRINTED}\``, screenshot: "shot" },
  moving_over: { server: "srv_1", serves: "rev_0", failed: PRINTED },
  also_moving_over: [{ server: "srv_2", serves: "rev_0", failed: PRINTED }],
};
const kept = {
  ...quiet,
  smoke: { status: 200, millis: 3, screenshot: "shot" },
  moving_over: { server: "srv_1", serves: "rev_0" },
  also_moving_over: [{ server: "srv_2", serves: "rev_0" }],
};
// One of which nothing more is known.
const bare: Deployment = { id: "rev_2", branch: "b", status: "ready", production: false, url: "", created_at: 2 };

test("a deployment is kept without what a build or an app printed, and otherwise as it came", () => {
  assert.deepEqual(KEPT["deployments.list"]([answered, bare]), [kept, bare]);
});

test("nor is it kept in the deployments a project holds", () => {
  const project: Project = {
    id: "prj_1",
    name: "shop",
    repo: "acme/shop",
    production_branch: "main",
    url: "https://shop.test",
    created_at: 1,
  };
  const held: Project = { ...project, production: answered, newest: answered };
  assert.deepEqual(KEPT["projects.get"](held), { ...project, production: kept, newest: kept });
  assert.deepEqual(KEPT["projects.list"]([held, project]), [{ ...project, production: kept, newest: kept }, project]);
});
