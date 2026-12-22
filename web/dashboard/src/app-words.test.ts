import assert from "node:assert/strict";
import { test } from "node:test";

import { appNote, fits, inStates, movingOver, runsOn } from "./app-words.ts";

const idle = (freezesIn: number) =>
  ({ state: "idle", server: "srv_1", freeze_after_seconds: 900, freezes_in_seconds: freezesIn }) as const;

test("an idle app says how long nobody has opened it and when it freezes, as the CLI does", () => {
  assert.equal(appNote(idle(660)), "Idle for 4 minutes: freezes in 11 unless someone opens it.");
  assert.equal(appNote(idle(840)), "Idle for 1 minute: freezes in 14 unless someone opens it.");
  assert.equal(appNote(idle(30)), "Idle for 14 minutes: freezes within a minute unless someone opens it.");
  assert.equal(appNote(idle(0)), "Idle for 15 minutes: freezes now unless someone opens it.");
});

test("a frozen app says the next visit wakes it, and one that runs or wakes says nothing more", () => {
  assert.equal(appNote({ state: "frozen", server: "srv_1" }), "Frozen: the next visit wakes it.");
  assert.equal(appNote({ state: "running", server: "srv_1" }), undefined);
  assert.equal(appNote({ state: "waking", server: "srv_1" }), undefined);
  assert.equal(appNote({ state: "idle", server: "srv_1" }), undefined, "its server did not say when it freezes");
});

test("an app its server stopped for filling its disk says why, as the CLI does", () => {
  const why =
    "its server stopped it: it was writing while the server's disk was nearly full. Deploy it again to start it";
  assert.equal(
    appNote({ state: "failed", server: "srv_1", why }),
    "Its server stopped it: it was writing while the server's disk was nearly full. Deploy it again to start it.",
  );
  assert.equal(appNote({ state: "failed", server: "srv_1" }), undefined, "an older control plane said no why");
});

test("a server says only the states its apps are in", () => {
  assert.equal(inStates({ running: 1, frozen: 2 }), "1 running, 2 frozen");
  assert.equal(inStates({ running: 2, stopped: 1 }), "2 running, 1 stopped for filling the disk");
  assert.equal(inStates({ idle: 1, waking: 1 }), "1 idle, 1 waking");
  assert.equal(inStates({}), "");
});

test("a server says how many more fit, or that none do, as `weft servers list` does", () => {
  assert.equal(fits({ productions: 3, previews: 7 }), "room for 3 more productions or 7 more projects' previews");
  assert.equal(fits({ productions: 1, previews: 3 }), "room for 1 more production or 3 more projects' previews");
  assert.equal(fits({ productions: 0, previews: 1 }), "room for 1 more project's previews, and no production");
  assert.equal(fits({ productions: 2, previews: 0 }), "room for 2 more productions");
  assert.equal(fits({ productions: 0, previews: 0 }), "full: new apps wait for another server");
});

test("a deployment production's server has yet to build says what is served meanwhile, and why a build failed", () => {
  const over = { server: "srv_1", serves: "rev_a" };
  const list = [
    { id: "rev_b", branch: "feature" },
    { id: "rev_a", branch: "main", commit: "707f7f3a91" },
  ];
  assert.equal(movingOver(over, list), "Being built on srv_1. Until it is ready, visitors get main@707f7f3.");
  assert.equal(movingOver(over, []), "Being built on srv_1. Until it is ready, visitors get rev_a.");
  assert.equal(
    movingOver({ ...over, failed: "npm run build exited 1" }, list),
    "srv_1 could not build it, and tries again. Until it can, visitors get main@707f7f3. Why: npm run build exited 1",
  );
  assert.equal(movingOver({ server: "srv_1" }, list), "Being built on srv_1.", "before its server has said");
});

test("a production spread across servers says which, its home first, and those not serving", () => {
  const on = (server: string, runs_as: "home" | "starting" | "serving" | "leaving") => ({ server, runs_as });
  assert.equal(runsOn([on("srv_1", "home"), on("srv_2", "serving")]), "Running on srv_1 and srv_2.");
  assert.equal(
    runsOn([on("srv_1", "home"), on("srv_2", "serving"), on("srv_3", "serving"), on("srv_4", "leaving")]),
    "Running on srv_1, srv_2 and srv_3; srv_4 leaving.",
  );
  assert.equal(runsOn([on("srv_1", "home"), on("srv_2", "starting")]), "Running on srv_1; srv_2 starting.");
  assert.equal(runsOn([]), undefined, "on its home alone");
  assert.equal(runsOn([on("srv_1", "home")]), undefined);
});
