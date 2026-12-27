// What the areas share: never works in the checkout when the step that makes its folder failed, says what became of a
// deployment it waited for in vain, and tells the operator's server from one whose id begins alike.
import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import test, { after } from "node:test";

const out = fs.mkdtempSync(path.join(os.tmpdir(), "walk-lib-"));
after(() => fs.rmSync(out, { recursive: true, force: true }));
Object.assign(process.env, { WALK_OUT: path.join(out, "walk"), WEFT_E2E: path.join(out, "e2e"), WALK_TREE: path.join(out, "tree"), WALK_PATIENCE: "1" });
const { area, built, commit, DEPLOY_ENDS, deployFolder, lacks, put, SRV_A, step, W } = await import("./lib.mjs");
area("lib", "What the areas share");

/** The line a step that does `fn` leaves in the job's log, with a control plane that answers `routes` and what it was asked. */
async function line(t, routes, fn) {
  const asked = [];
  const control = http.createServer((req, res) => {
    asked.push(req.url);
    res.statusCode = routes[req.url] ? 200 : 404;
    res.end(JSON.stringify(routes[req.url] ?? { code: "not_found" }));
  });
  await new Promise((yes) => control.listen(0, "127.0.0.1", yes));
  const log = t.mock.method(console, "log", () => {});
  try {
    await step("a step", () => fn({ token: "made-up", base: `http://127.0.0.1:${control.address().port}` }));
    return { said: log.mock.calls.map((call) => call.arguments[0]).join("\n"), asked };
  } finally {
    log.mock.restore();
    control.close();
  }
}
const DEPLOYMENTS = "/v1/projects/in-one/deployments";
const deployment = (more) => ({ [DEPLOYMENTS]: [{ id: "rev_one", status: "building", error: null, ...more }] });
const printed = (...lines) => ({ [`${DEPLOYMENTS}/rev_one/logs`]: { lines: lines.map((text, seq) => ({ seq, text })), next: lines.length } });

test("writes and commits nothing where a step that failed left no folder", async () => {
  const was = process.cwd();
  fs.mkdirSync(path.join(out, "checkout"));
  process.chdir(path.join(out, "checkout"));
  try {
    let folder;
    assert.throws(() => put(folder, { "server.js": "x" }), /no folder to work in/);
    await assert.rejects(commit(folder, "v2"), /no folder to work in/);
    assert.deepEqual(fs.readdirSync("."), []);
  } finally {
    process.chdir(was);
  }
});
test("a deploy of a folder that fails says so at once, and no deployment is waited for", async (t) => {
  fs.mkdirSync(path.dirname(W), { recursive: true });
  fs.writeFileSync(W, "#!/bin/sh\necho 'error: uploads are unavailable: timed out' >&2\nexit 8\n", { mode: 0o755 });
  const { said, asked } = await line(t, { [DEPLOYMENTS]: [] }, ({ token, base }) => deployFolder("in-one", out, { token, api: base, timeout: 1000 }));
  assert.match(said, /^\[lib\] FAIL .*`weft deploy in-one --folder \.` ended 8, not 0: error: uploads are unavailable: timed out/);
  assert.deepEqual(asked, []);
});
test("a wait for a deployment that was never made says that there is none, and how the logs it was given end", async (t) => {
  const logs = { "the control plane's log": () => "1\n2\n3\n4\n5\nrefused: 503\n\n", "m's agent's log": () => fs.readFileSync(path.join(out, "no-such.log"), "utf8") };
  const { said } = await line(t, { [DEPLOYMENTS]: [] }, (to) => built("in-one", { ...to, timeout: 100, logs }));
  assert.match(said, /in-one's deployment to end: not within 0\.1 s; in-one has no deployment; the control plane's log ends: 2 \| 3 \| 4 \| 5 \| refused: 503; m's agent's log cannot be read: ENOENT/);
});
test("a wait for a deployment that does not end says its status, its error and what its build last printed", async (t) => {
  const waits = (routes, more) => line(t, routes, (to) => built("in-one", { ...to, timeout: 100, ...more })).then(({ said }) => said);
  const lines = Array.from({ length: 9 }, (_, i) => `line ${i}`);
  assert.match(await waits({ ...deployment({ error: "no room\non m\n1\n2\n3\n4\n5" }), ...printed(...lines) }), /; rev_one is building, its error: no room \| on m \| 1 \| 2 \| 3 \| 4 \| 5, its build's output ends: line 4 \| line 5 \| line 6 \| line 7 \| line 8 \(/);
  assert.match(await waits({ ...deployment(), ...printed() }), /; rev_one is building, its error: none, its build's output ends: nothing \(/);
  assert.match(await waits(deployment(), { id: "rev_two" }), /; in-one has no deployment rev_two \(/);
  assert.match(await waits({}), /not within 0\.1 s \(in-one's deployments: 404 .*\); what became of it is not known: in-one's deployments: 404/);
});
test("a list that holds the operator's server is told from one with a server whose id begins alike", () => {
  const listed = (id) => `ID                    AGENT  STATUS\n${id}  0.0.0  online\n`;
  lacks(listed("srv_a2vm8yvtjqq568r2"), SRV_A);
  assert.throws(() => lacks(listed("srv_a"), SRV_A), /holds/);
  assert.throws(() => lacks(JSON.stringify([{ id: "srv_a" }]), SRV_A), /holds/);
});

/** The steps in `text`, an area's, that wait for a deployment and have a limit of their own that ends no later than its. */
function endsBeforeItsDeploy(text) {
  const lines = text.split("\n");
  return lines.flatMap((line, at) => {
    const indent = /^( *)await step\(/.exec(line)?.[1];
    if (indent === undefined) return [];
    const last = line.endsWith(");") ? at : lines.findIndex((other, i) => i > at && other.startsWith(`${indent}}`));
    const limit = /\}, \{[^{}]*\btimeout: ([\d_]+)[^{}]*\}\);$/.exec(lines[last])?.[1];
    const waits = /\b(deploy|deployFolder)\(|\bbuilt\((?!.*\btimeout:)/.test(lines.slice(at, last + 1).join("\n"));
    return waits && limit && Number(limit.replaceAll("_", "")) <= DEPLOY_ENDS ? [line.trim()] : [];
  });
}
test("a step that waits for a deployment has a longer limit than the deployment", () => {
  // As it stood in previews.mjs: on a slow machine it said "took longer than 120 s", and not what became of the deploy.
  const step = (limit) => `await step("a private repository deploys", async () => {\n  await deploy("attic", [], { token: pia.token, as: "pv-pia" });\n  await box.stop();\n}${limit});`;
  assert.equal(endsBeforeItsDeploy(step(", { timeout: 120_000 }")).length, 1);
  assert.deepEqual([step(""), step(", { timeout: 240_000 }"), step(", { timeout: 120_000 }").replace("deploy(", "visit(")].flatMap(endsBeforeItsDeploy), []);
  const areas = new URL("./areas/", import.meta.url);
  const found = fs.readdirSync(areas).flatMap((file) => endsBeforeItsDeploy(fs.readFileSync(new URL(file, areas), "utf8")).map((what) => `${file}: ${what}`));
  assert.deepEqual(found, [], "give each more than DEPLOY_ENDS, or no limit of its own");
});
