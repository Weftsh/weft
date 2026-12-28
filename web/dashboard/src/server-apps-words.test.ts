import assert from "node:assert/strict";
import { test } from "node:test";

import { fits, inStates } from "./server-apps-words.ts";

test("a server says only the states its apps are in", () => {
  assert.equal(inStates({ running: 1, frozen: 2 }), "1 running, 2 frozen");
  assert.equal(inStates({ running: 2, stopped: 1 }), "2 running, 1 stopped for filling the disk");
  assert.equal(inStates({ idle: 1, waking: 1 }), "1 idle, 1 waking");
  assert.equal(inStates({}), "");
});

/** What is said of a server with `free_mb` left that carries `labels`, counted as the control plane counts it. */
function said(free_mb: number, labels: readonly string[], takes_memory = true): string {
  const count = (label: string, mb: number) => (labels.includes(label) ? Math.floor(free_mb / mb) : 0);
  const room = { productions: count("prod", 512), previews: count("preview", 256), free_mb, takes_memory };
  return fits(room, labels);
}

const EVERY = ["build", "preview", "prod"];
const FULL = "full: new apps wait for another server";
const LESS = "room only for an app set to less memory";

test("a server says what is free and which apps that is room for, as `weft servers list` does", () => {
  assert.equal(
    said(1800, EVERY),
    "1,800 MB free: room for 3 more productions (512 MB each) or 7 more projects' previews (256 MB each)",
  );
  assert.equal(
    said(512, EVERY),
    "512 MB free: room for 1 more production (512 MB) or 2 more projects' previews (256 MB each)",
  );
  for (const free of [511, 300, 256]) {
    const previews = "room for 1 more project's previews (256 MB), and no production at 512 MB";
    assert.equal(said(free, EVERY), `${free} MB free: ${previews}`);
  }
  for (const free of [255, 200, 128]) assert.equal(said(free, EVERY), `${free} MB free: ${LESS}`);
  assert.equal(said(127, EVERY), FULL);
  assert.equal(said(0, EVERY), FULL);
});

test("a server leaves out the kind its labels do not take", () => {
  assert.equal(said(1800, ["prod"]), "1,800 MB free: room for 3 more productions (512 MB each)");
  assert.equal(said(511, ["prod"]), `511 MB free: ${LESS}`);
  assert.equal(said(128, ["prod"]), `128 MB free: ${LESS}`);
  assert.equal(said(127, ["prod"]), FULL);
  const previews = ["build", "preview"];
  assert.equal(said(1800, previews), "1,800 MB free: room for 7 more projects' previews (256 MB each)");
  assert.equal(said(300, previews), "300 MB free: room for 1 more project's previews (256 MB)");
  assert.equal(said(200, previews), `200 MB free: ${LESS}`);
});

test("a server whose agent takes no figures is full once Weft's own do not fit", () => {
  const previews = "room for 1 more project's previews (256 MB), and no production at 512 MB";
  assert.equal(said(300, EVERY, false), `300 MB free: ${previews}`);
  assert.equal(said(255, EVERY, false), FULL);
  assert.equal(said(128, EVERY, false), FULL);
  assert.equal(said(512, ["prod"], false), "512 MB free: room for 1 more production (512 MB)");
  assert.equal(said(511, ["prod"], false), FULL);
});
