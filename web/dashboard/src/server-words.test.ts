import assert from "node:assert/strict";
import { test } from "node:test";

import type { Move, Server } from "@weft/sdk";

import { keyAfterInstall, revokedKey, rotatedKey } from "./key-words.ts";
import {
  destroyed,
  diagnosed,
  diagnosisFile,
  drained,
  forwards,
  inTeam,
  moving,
  offlineWords,
  removed,
  roomOn,
  seen,
  takes,
  undrained,
} from "./server-words.ts";

const server = (memory_mb: number | undefined, reserved_mb: number): Server => ({
  id: "srv_a",
  agent_version: "0.0.0",
  status: "online",
  first_seen: 0,
  last_seen: 0,
  memory_mb,
  reserved_mb,
});

test("groups the digits of a server's memory by three, however large it is", () => {
  const text = (memory_mb: number) => roomOn({ reserved_mb: 0, memory_mb } as Server)?.text;
  const as = new Intl.NumberFormat("en");
  for (const mb of [512, 1024, 65_536, 999_999, 1_048_576, 12_582_912])
    assert.equal(text(mb), `0 MB of ${as.format(mb)} MB set aside`);
});

test("a server's room says how much its apps set aside of all it has, and how full that is", () => {
  assert.deepEqual(roomOn(server(2048, 1024)), {
    text: "1,024 MB of 2,048 MB set aside",
    used: 0.5,
    full: false,
  });
});

test("a server the API counts no room on is full only with less free than the least an app is set to", () => {
  assert.equal(roomOn(server(2048, 2048))?.full, true);
  assert.equal(roomOn(server(2048, 1921))?.full, true);
  assert.equal(roomOn(server(2048, 1920))?.full, false);
  assert.equal(roomOn({ ...server(2048, 1024), status: "draining" })?.fits, undefined);
});

test("a server the API counts the room on says what is free and what fits, by what it takes, or that it is full", () => {
  const counted = (
    free_mb: number,
    productions: number,
    previews: number,
    more: Partial<Server> = {},
    takes = true,
  ) => ({
    ...server(4096, 4096 - free_mb),
    labels: ["build", "preview", "prod"],
    room: { productions, previews, free_mb, takes_memory: takes },
    ...more,
  });
  assert.deepEqual(roomOn(counted(1800, 3, 7)), {
    text: "2,296 MB of 4,096 MB set aside",
    used: 2296 / 4096,
    full: false,
    fits: "1,800 MB free: room for 3 more productions (512 MB each) or 7 more projects' previews (256 MB each)",
  });
  assert.equal(
    roomOn(counted(300, 0, 1))?.fits,
    "300 MB free: room for 1 more project's previews (256 MB), and no production at 512 MB",
  );
  assert.equal(
    roomOn(counted(300, 0, 1, { labels: ["preview"] }))?.fits,
    "300 MB free: room for 1 more project's previews (256 MB)",
  );
  const less = roomOn(counted(200, 0, 0));
  assert.deepEqual([less?.full, less?.fits], [false, "200 MB free: room only for an app set to less memory"]);
  assert.equal(roomOn(counted(128, 0, 0))?.full, false);
  for (const full of [roomOn(counted(127, 0, 0)), roomOn(counted(200, 0, 0, {}, false))])
    assert.deepEqual([full?.full, full?.fits], [true, undefined], "the page says it in words of its own");
});

test("a server whose size is not known yet says only what is set aside, or nothing", () => {
  assert.deepEqual(roomOn(server(undefined, 512)), {
    text: "512 MB set aside",
    full: false,
  });
  assert.equal(roomOn(server(undefined, 0)), undefined);
});

test("what a server takes reads as one phrase, in a fixed order", () => {
  assert.equal(takes(["build", "prod", "preview"]), "Takes production apps, previews and builds");
  assert.equal(takes(["preview", "build"]), "Takes previews and builds");
  assert.equal(takes(["prod"]), "Takes production apps");
});

test("a removed server is the team's no more, though the API still lists it", () => {
  const gone = { ...server(2048, 0), id: "srv_b", status: "removed" };
  assert.deepEqual(
    inTeam([server(2048, 0), gone]).map((s) => s.id),
    ["srv_a"],
  );
});

test("removing a server says what Weft did, and what is left to run there when it could not take itself off", () => {
  assert.equal(removed({ id: "srv_a", taken_off: true }), "Removed srv_a and took Weft off it.");
  assert.equal(removed({ id: "srv_a", taken_off: false }), "Removed srv_a.");
  const left = "Weft could not take itself off srv_a (no route to host): run `sudo weft-uninstall` on it";
  assert.equal(
    removed({ id: "srv_a", taken_off: false, left }),
    `Removed srv_a: its agent is answered no more.\n${left}.`,
  );
  const key =
    "Weft could not take its SSH key off srv_a (no route to host), and holds it no more: remove this line from ~/.ssh/authorized_keys there:\n  ssh-ed25519 AAAA weft@srv_a";
  assert.equal(
    removed({ id: "srv_a", taken_off: true, left: key }),
    `Removed srv_a and took Weft off it.\n${key}`,
    "the key's line last, with no full stop after it",
  );
});

test("removing or destroying a server says each custom domain that still pointed at it, last", () => {
  const domain = {
    domain: "example.com",
    url: "https://example.com",
    records: [{ type: "A" as const, name: "@", zone: "example.com", value: "203.0.113.2" }],
  };
  assert.equal(
    removed({ id: "srv_a", taken_off: true, repoint: [domain] }),
    "Removed srv_a and took Weft off it.\nexample.com still pointed at srv_a: point its A record at 203.0.113.2.",
  );
  assert.equal(destroyed({ id: "srv_b", provider: "hetzner" }), "Destroyed srv_b in hetzner.");
  assert.match(
    destroyed({ id: "srv_b", provider: "hetzner", repoint: [{ ...domain, records: [] }] }),
    /whose agent has not said its address yet\.$/,
  );
});

test("removing or destroying a server says what to do about the bucket's key it was handed, before a line to copy", () => {
  const bucket_key = { bucket: "acme-weft", access_key_id: "AKIAACME", advice: "srv_a could read the key AKIAACME" };
  assert.equal(
    removed({ id: "srv_a", taken_off: true, left: "remove this line:\n  ssh-ed25519 AAAA", bucket_key }),
    "Removed srv_a and took Weft off it.\nsrv_a could read the key AKIAACME.\nremove this line:\n  ssh-ed25519 AAAA",
  );
  const left = "run `sudo weft-uninstall` on it";
  const records = [{ type: "A" as const, name: "@", zone: "example.com", value: "203.0.113.2" }];
  const repoint = [{ domain: "example.com", url: "https://example.com", records }];
  assert.deepEqual(
    removed({ id: "srv_a", taken_off: false, left, bucket_key, repoint }).split("\n"),
    [
      "Removed srv_a: its agent is answered no more.",
      "run `sudo weft-uninstall` on it.",
      "srv_a could read the key AKIAACME.",
      "example.com still pointed at srv_a: point its A record at 203.0.113.2.",
    ],
    "each thing to do by hand on a line of its own",
  );
  assert.equal(
    destroyed({ id: "srv_a", provider: "hetzner", bucket_key }),
    "Destroyed srv_a in hetzner.\nsrv_a could read the key AKIAACME.",
  );
});

const LINE = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOldKey weft@srv_a";
const LEFT = `Weft could not take the key off srv_a (no route to host): remove this line from ~/.ssh/authorized_keys there:\n  ${LINE}`;

test("rotating a key says what Weft did, the command that adds a key made after a revoke, or the old key left on", () => {
  assert.deepEqual(rotatedKey({ id: "srv_a", public_key: "k" }), {
    text: "Rotated srv_a's SSH key: the new one is on the server, checked, and the old one is off it.",
  });
  const add_key = `ssh deploy@203.0.113.7 "mkdir -p ~/.ssh && echo '${LINE}' >> ~/.ssh/authorized_keys"`;
  const made = rotatedKey({ id: "srv_a", public_key: "k", add_key });
  assert.equal(made.text, "Made a new SSH key for srv_a.");
  assert.equal(made.command, add_key);
  const left = rotatedKey({ id: "srv_a", public_key: "k", left: LEFT });
  assert.equal(
    left.caption,
    "Weft could not take the key off srv_a (no route to host): remove this line from ~/.ssh/authorized_keys there:",
  );
  assert.equal(left.command, LINE, "the line alone, to copy");
});

test("an install says what becomes of Weft's key, as the CLI does, and nothing where the API does not say", () => {
  const installed = { id: "srv_a", system: "Ubuntu", arch: "x86_64", log: "" };
  assert.equal(
    keyAfterInstall({ ...installed, keeps_ssh_key: false }),
    "Weft gives up its SSH key to srv_a once the server's agent has called in, within about a minute. " +
      "To give Weft a new one later: `weft servers rotate-key srv_a`.",
  );
  assert.equal(
    keyAfterInstall({ ...installed, keeps_ssh_key: true }),
    "Weft keeps its SSH key to srv_a. `weft servers revoke-key srv_a` takes it off.",
  );
  assert.equal(keyAfterInstall(installed), undefined);
});

test("revoking a key says it is forgotten, and the line to remove by hand when Weft could not reach the server", () => {
  assert.match(
    revokedKey({ id: "srv_a", taken_off: true }).text,
    /^Weft holds no SSH key for srv_a now, and the key is off the server\./,
  );
  assert.equal(revokedKey({ id: "srv_a", taken_off: false }).text, "Weft held no SSH key for srv_a already.");
  const left = revokedKey({ id: "srv_a", taken_off: false, left: LEFT });
  assert.equal(left.text, "Weft holds no SSH key for srv_a now. Its agent carries on over its own connection.");
  assert.equal(left.command, LINE);
});

test("a move says where the app goes and what it waits for now, as `weft servers list` says it", () => {
  const move = { id: "mov_1", app: "shop", from: "srv_a", to: "srv_b" } as const;
  assert.equal(moving({ ...move, phase: "booked" }), "Moving shop from srv_a to srv_b: srv_b is getting its build.");
  assert.equal(moving({ ...move, phase: "staged" }), "Moving shop from srv_a to srv_b: srv_a is handing it over.");
  assert.equal(moving({ ...move, phase: "switched" }), "Moving shop from srv_a to srv_b: srv_b is starting it.");
  assert.equal(
    moving({ ...move, phase: "started" }),
    "Moving shop from srv_a to srv_b: srv_a forwards its requests until its names point at srv_b.",
  );
});

test("a domain a server still forwards says the record that ends it, or what that waits for", () => {
  const record = { type: "A", name: "@", zone: "shop.example", value: "203.0.113.2" } as const;
  const domain = { domain: "shop.example", url: "https://shop.example" };
  assert.deepEqual(forwards({ ...domain, records: [record] }), [
    "Forwards shop.example until its A record points at 203.0.113.2.",
  ]);
  assert.match(forwards(domain)[0] ?? "", /whose agent has not said its address yet\.$/);
});

test("a drain says the move it began, the apps after it, and each record to change last", () => {
  const move = { id: "mov_1", app: "shop", from: "srv_a", to: "srv_b", phase: "booked" } as const;
  const record = { type: "A", name: "@", zone: "shop.example", value: "203.0.113.2" } as const;
  const repoint = [{ domain: "shop.example", url: "https://shop.example", records: [record] }];
  assert.equal(
    drained({ id: "srv_a", apps: 1, moving: move, repoint }),
    "Moving shop from srv_a to srv_b.\nPoint shop.example's A record at srv_b's address, 203.0.113.2.",
  );
  assert.equal(
    drained({ id: "srv_a", apps: 2, moving: move }),
    "Moving shop from srv_a to srv_b: srv_a is draining, and its other app moves after it.",
  );
  assert.match(drained({ id: "srv_a", apps: 3, moving: move }), /its other 2 apps move after it, one at a time\.$/);
  assert.equal(drained({ id: "srv_a", apps: 0 }), "srv_a is draining, and runs no apps.");
});

// `bins/cli/src/output_servers_tests.rs` holds the CLI to the same words.
test("a drain names the services that stay on the server and what to do with them, before the records to change", () => {
  const one =
    "shop-db stays on srv_1 and goes on running: a service does not move. To have it on another server, back it up, delete it once the backup is complete, then provision it there, restore the backup and link it to its apps again.";
  const several = (names: string) =>
    `${names} stay on srv_1 and go on running: a service does not move. To have one on another server, back it up, delete it once its backup is complete, then provision it there, restore the backup and link it to its apps again.`;
  for (const [services, stay] of [
    [["shop-db"], one],
    [["cache", "shop-db"], several("cache and shop-db")],
    [["cache", "search", "shop-db"], several("cache, search and shop-db")],
  ] as const) {
    assert.equal(drained({ id: "srv_1", apps: 0, services }), `srv_1 is draining, and runs no apps.\n${stay}`);
  }
  const moving = { id: "mov_1", app: "shop", from: "srv_1", to: "srv_2", phase: "booked" } as const;
  const record = { type: "A", name: "@", zone: "shop.example", value: "203.0.113.2" } as const;
  const repoint = [{ domain: "shop.example", url: "https://shop.example", records: [record] }];
  assert.equal(
    drained({ id: "srv_1", apps: 1, moving, repoint, services: ["shop-db"] }),
    `Moving shop from srv_1 to srv_2.\n${one}\nPoint shop.example's A record at srv_2's address, 203.0.113.2.`,
  );
});

test("says a server takes apps again, and which move goes on, as the CLI does", () => {
  const move: Move = { id: "mov_1", app: "shop's production", from: "srv_a", to: "srv_b", phase: "staged" };
  assert.equal(
    undrained({ id: "srv_a", was_draining: true, moving: move }),
    "srv_a takes apps again. shop's production still moves to srv_b, as it had begun to; nothing more moves off srv_a.",
  );
  assert.equal(
    undrained({ id: "srv_a", was_draining: true }),
    "srv_a takes apps again. The apps already moved off it stay moved.",
  );
  assert.equal(undrained({ id: "srv_a", was_draining: false }), "srv_a was not draining: it takes apps.");
});

test("names a diagnosis's file for the server and the day it was made", () => {
  assert.equal(diagnosisFile("srv_a", Date.UTC(2026, 11, 5, 23, 59)), "weft-srv_a-2026-12-05.json");
  assert.equal(diagnosisFile("srv_a", Date.UTC(2027, 0, 1)), "weft-srv_a-2027-01-01.json");
  assert.equal(
    diagnosed("weft-srv_a-2026-12-05.json"),
    "Saved weft-srv_a-2026-12-05.json. Send it to support: nothing in it is secret.",
  );
});

test("an offline server says its apps keep serving while its router answers, and start elsewhere once it does not", () => {
  const offline: Server = { ...server(2048, 512), status: "offline", apps: ["shop"] };
  assert.match(offlineWords(offline), /keep serving while its router answers/);
  assert.match(offlineWords(offline), /start on the team's other servers if it stops/);
  assert.equal(offlineWords({ ...offline, apps: [] }), "It takes no apps until it is back.");
  assert.equal(offlineWords({ ...server(2048, 0), status: "offline" }), "It takes no apps until it is back.");
});

const MINUTE = 60_000;
/** 06:16 UTC on Tuesday 22 December 2026. */
const NOW = Date.UTC(2026, 11, 22, 6, 16);
/** A server of each status, made or connected at 05:50 and last heard from at 06:01. */
const heard = (status: string): Server => ({
  ...server(2048, 0),
  status,
  first_seen: NOW - 26 * MINUTE,
  last_seen: NOW - 15 * MINUTE,
});

test("a server on an old list says at what time it was last heard of, which no time that passes changes", () => {
  for (const now of [NOW, NOW + 60 * MINUTE]) {
    assert.equal(seen(heard("online"), now, "UTC"), "last called at 06:01");
    assert.equal(seen(heard("offline"), now, "UTC"), "last called at 06:01");
    assert.equal(seen(heard("draining"), now, "UTC"), "last called at 06:01");
    assert.equal(seen(heard("provisioning"), now, "UTC"), "made at 05:50");
    assert.equal(seen(heard("not installed"), now, "UTC"), "connected at 05:50");
  }
});

test("a time from before today carries its day on an old list", () => {
  const tomorrow = NOW + 24 * 60 * MINUTE;
  assert.equal(seen(heard("online"), tomorrow, "UTC"), "last called at Tue 22 Dec 06:01");
  assert.equal(seen(heard("not installed"), tomorrow, "UTC"), "connected at Tue 22 Dec 05:50");
});

test("a server on a current list says how long ago it was last heard of", () => {
  const ago = (status: string) => ({
    ...heard(status),
    first_seen: Date.now() - 26 * MINUTE,
    last_seen: Date.now() - 15 * MINUTE,
  });
  assert.equal(seen(ago("online"), undefined), "last called 15 minutes ago");
  assert.equal(seen(ago("provisioning"), undefined), "made 26 minutes ago");
  assert.equal(seen(ago("not installed"), undefined), "connected 26 minutes ago");
});
