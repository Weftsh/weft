// The agent's own words for how it runs apps and builds are found in its log, as it prints them (bins/agent/src/lines.rs).
import assert from "node:assert/strict";
import { test } from "node:test";
import { howTheyRun, onOneLine } from "./agent-lines.mjs";

test("they are found after their level, whatever else the agent says", () => {
  const said = [
    ' INFO weft agent version="0.0.0" control_plane="http://127.0.0.1:9" server=srv_plain',
    ' INFO apps run in containers, each held to its limits engine="runc"',
    ' WARN frozen apps are stopped, and started afresh when woken error="runc runs here without CAP_SYS_RESOURCE, which CRIU needs"',
    ' WARN builds run as plain processes of the agent\'s user, isolated from nothing error="no buildah: apps run in containers"',
    "",
  ].join("\n");
  assert.deepEqual(howTheyRun(said), [
    'apps run in containers, each held to its limits engine="runc"',
    'builds run as plain processes of the agent\'s user, isolated from nothing error="no buildah: apps run in containers"',
  ]);
});

test("all it printed is told on one line, and that it printed nothing", () => {
  assert.equal(onOneLine(" INFO starting\n\n WARN apps are not run error=\"no runc\"\n"), 'INFO starting; WARN apps are not run error="no runc"');
  assert.equal(onOneLine("\n"), "nothing");
});
