import assert from "node:assert/strict";
import { test } from "node:test";

import type { Server } from "@weft/sdk";

import { roomOn, takes } from "./server-words.ts";

const server = (memory_mb: number | undefined, reserved_mb: number): Server => ({
  id: "srv_a",
  agent_version: "0.0.0",
  status: "online",
  first_seen: 0,
  last_seen: 0,
  memory_mb,
  reserved_mb,
});

test("a server's room says how much its apps set aside of all it has, and how full that is", () => {
  assert.deepEqual(roomOn(server(2048, 1024)), { text: "1,024 MB of 2,048 MB set aside", used: 0.5, full: false });
});

test("a server with less free than the smallest app is full: new apps wait for another server", () => {
  assert.equal(roomOn(server(2048, 2048))?.full, true);
  assert.equal(roomOn(server(2048, 1900))?.full, true);
  assert.equal(roomOn(server(2048, 1792))?.full, false);
});

test("a server whose size is not known yet says only what is set aside, or nothing", () => {
  assert.deepEqual(roomOn(server(undefined, 512)), { text: "512 MB set aside", full: false });
  assert.equal(roomOn(server(undefined, 0)), undefined);
});

test("what a server takes reads as one phrase, in a fixed order", () => {
  assert.equal(takes(["build", "prod", "preview"]), "Takes production apps, previews and builds");
  assert.equal(takes(["preview", "build"]), "Takes previews and builds");
  assert.equal(takes(["prod"]), "Takes production apps");
});
