// What a tab keeps of the installs it began: one at a time for each server, there for whoever comes back to the page,
// and gone with everything else once the tab acts for another team.

import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";

import { call } from "@weft/sdk";

import { forgetInstall, install, installOf } from "./installs.ts";
import { began, read } from "./use-operation.ts";

let sent: { readonly answer: (body: unknown, status?: number) => void }[];

/** The team the tab acts for, as each answer names it. */
let team = "a";

Object.assign(globalThis, { document: { cookie: "weft_mark=m1" }, location: { protocol: "http:" } });

/** A tab signed in to team `a`, which has pressed nothing yet. */
beforeEach(async () => {
  sent = [];
  team = "a";
  globalThis.fetch = (() =>
    new Promise<Response>((resolve) => {
      const answer = (body: unknown, status = 200) =>
        resolve(new Response(JSON.stringify(body), { status, headers: { "x-weft-team": team } }));
      sent.push({ answer });
    })) as typeof fetch;
  const me = read("auth.whoami", {}, "never");
  sent[0]?.answer({ login: "octocat", team });
  await me;
  sent = [];
  forgetInstall("srv_1");
});

/** Presses an install button, as `install-server.tsx` sends it. */
const press = (id: string, password?: string) =>
  install(id, password ? "password" : "key", () => call("servers.install", password ? { id, password } : { id }));

const refusal = { code: "unreachable", message: "nothing listens there" };

test("a second press while the first runs sends nothing, whichever button it was", async () => {
  const first = press("srv_1");
  assert.equal(await press("srv_1", "hunter2"), false);
  assert.equal(sent.length, 1);
  const running = installOf("srv_1");
  assert.equal(running?.state === "running" && running.way, "key");
  sent[0]?.answer({ id: "srv_1", system: "Ubuntu", arch: "x86_64", log: "" });
  assert.equal(await first, true);
  const done = installOf("srv_1");
  assert.equal(done?.state, "installed");
  assert.equal(done?.state === "installed" && running?.state === "running" && done.since === running.since, true);
});

test("a refused install says why, keeps no password, and can be tried again", async () => {
  const first = press("srv_1", "hunter2");
  assert.ok(!JSON.stringify(installOf("srv_1")).includes("hunter2"));
  sent[0]?.answer(refusal, 422);
  assert.equal(await first, false);
  const refused = installOf("srv_1");
  assert.equal(refused?.state === "refused" && refused.why, "nothing listens there");
  assert.ok(!JSON.stringify(refused).includes("hunter2"));
  const second = press("srv_1");
  assert.equal(installOf("srv_1")?.state, "running", "the reason goes with the next press");
  sent[1]?.answer(refusal, 422);
  await second;
});

test("installs of two servers run side by side", async () => {
  const both = [press("srv_1"), press("srv_2")];
  assert.equal(sent.length, 2);
  for (const { answer } of sent) answer(refusal, 422);
  await Promise.all(both);
  forgetInstall("srv_2");
});

test("once the tab acts for another team, its installs are gone, and a late answer brings none back", async () => {
  const at = began();
  const late = press("srv_1");
  team = "b";
  const now = read("auth.whoami", {}, "never");
  sent[1]?.answer({ login: "octocat", team });
  await now.catch(() => undefined);
  assert.ok(began() > at, "the tab began afresh");
  assert.equal(installOf("srv_1"), undefined);
  sent[0]?.answer({ id: "srv_1", system: "Ubuntu", arch: "x86_64", log: "" });
  await late;
  assert.equal(installOf("srv_1"), undefined);
});
