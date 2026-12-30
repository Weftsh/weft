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

/** The line a step that does `fn` leaves in the job's log, with a control plane that answers `routes` (a function is asked each time) and what it was asked. */
async function line(t, routes, fn) {
  const asked = [];
  const control = http.createServer((req, res) => {
    asked.push(req.url);
    const route = routes[req.url];
    res.statusCode = route ? 200 : 404;
    res.end(JSON.stringify((typeof route === "function" ? route() : route) ?? { code: "not_found" }));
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
// The release walk 52664365542: a step asked production at its branch's preview, which is closed to strangers, for 90 s.
test("a deployment that is ready and still to go live is waited for, and answered with production's address", async (t) => {
  const [preview, production] = ["https://main--in-one-x.preview.example.com", "https://in-one-x.example.com"];
  const one = { id: "rev_one", status: "ready", running: { site: true } };
  const [going, live] = [{ ...one, production: false, going_live: true, url: preview }, { ...one, production: true, url: production }];
  let reads = 0;
  let found;
  const { said } = await line(t, { [DEPLOYMENTS]: () => [(reads += 1) > 2 ? live : going] }, async (to) => (found = await built("in-one", to)));
  assert.equal(found?.url, production, said);
  const never = await line(t, { [DEPLOYMENTS]: [going], ...printed("done") }, (to) => built("in-one", { ...to, timeout: 100 }));
  assert.match(never.said, /; rev_one is ready and still to go live, its error: none, its build's output ends: done \(/);
});
test("a deployment that failed is judged at once, with its status and its error", async (t) => {
  const { said } = await line(t, { ...deployment({ status: "failed", error: "no room on m" }), ...printed("done") }, (to) => built("in-one", to));
  assert.match(said, /in-one's deployment is failed, not ready: .*"error":"no room on m"/);
});
test("a list that holds the operator's server is told from one with a server whose id begins alike", () => {
  const listed = (id) => `ID                    AGENT  STATUS\n${id}  0.0.0  online\n`;
  lacks(listed("srv_a2vm8yvtjqq568r2"), SRV_A);
  assert.throws(() => lacks(listed("srv_a"), SRV_A), /holds/);
  assert.throws(() => lacks(JSON.stringify([{ id: "srv_a" }]), SRV_A), /holds/);
});

/** The lines of `lines` from `at` to the end of what begins there, and the number of the last. */
function whole(lines, at) {
  const indent = /^ */.exec(lines[at])[0];
  // A line that ends with a comma goes on: `}).listen(3000);\n`,` is the end of a string, not of the step it stands in.
  // `=>` at the end of its line: what it answers is on the next, two spaces in.
  const ends = lines[at].endsWith("=>") ? (other) => other.endsWith(";") && /^ */.exec(other)[0].length <= indent.length + 2 : (other) => other.startsWith(`${indent}}`) && !other.endsWith(",");
  const last = /[;}]$/.test(lines[at]) ? at : lines.findIndex((other, i) => i > at && ends(other));
  return [lines.slice(at, last + 1).join("\n"), last];
}
/** The longest wait for a deployment in `text`: a call's own `timeout:`, or DEPLOY_ENDS; `helpers` are waits by name. */
function longestWait(text, helpers) {
  const waits = [...text.matchAll(/(?<![.\w])(\w+)\(/g)].map(({ 1: name, 0: { length }, index }) => {
    if (helpers.has(name)) return helpers.get(name);
    if (!["built", "deploy", "deployFolder"].includes(name)) return 0;
    let end = index + length;
    for (let open = 1; open > 0 && end < text.length; end += 1) open += { "(": 1, ")": -1 }[text[end]] ?? 0;
    // `deploy` gives its `timeout:` to the command, and waits for the deployment as long as ever.
    const own = name !== "deploy" && /\btimeout: ([\d_]+)/.exec(text.slice(index, end))?.[1];
    return own ? Number(own.replaceAll("_", "")) : DEPLOY_ENDS;
  });
  return Math.max(0, ...waits);
}
/** The functions in `text` that wait for a deployment, each with its longest wait; `helpers` are those it may call. */
function waiting(text, helpers = new Map()) {
  const lines = text.split("\n");
  const found = new Map(helpers);
  lines.forEach((line, at) => {
    const name = /^ *(?:export )?(?:const (\w+) = (?:async )?(?:\(.*\)|\w+) =>|(?:async )?function (\w+)\()/.exec(line)?.slice(1).find(Boolean);
    if (!name) return;
    const wait = longestWait(whole(lines, at)[0].slice(line.indexOf(name) + name.length + 1), found);
    // One of its own by a shared one's name is not the shared one.
    if (wait) found.set(name, wait);
    else found.delete(name);
  });
  return found;
}
/** The steps in `text`, an area's, that wait for a deployment and have a limit of their own that ends no later than its. */
function endsBeforeItsDeploy(text, shared) {
  const lines = text.split("\n");
  const helpers = waiting(text, shared);
  return lines.flatMap((line, at) => {
    if (!/^ *await step\(/.test(line)) return [];
    const [body, last] = whole(lines, at);
    const limit = /\}, \{[^{}]*\btimeout: ([\d_]+)[^{}]*\}\);$/.exec(lines[last])?.[1];
    return limit && Number(limit.replaceAll("_", "")) <= longestWait(body, helpers) ? [line.trim()] : [];
  });
}
test("a step that waits for a deployment has a longer limit than the deployment", () => {
  // As it stood in previews.mjs: on a slow machine it said "took longer than 120 s", and not what became of the deploy.
  const step = (limit, wait = `deploy("attic", [], { token: pia.token, as: "pv-pia" })`) => `await step("a private repository deploys", async () => {\n  await ${wait};\n  await box.stop();\n}${limit});`;
  const short = ", { timeout: 120_000 }";
  // As it stood in cutoff.mjs: the wait is in a helper of the area, and has a time of its own.
  const ends = `const ends = (one, status) => built("cut", { id: one, status, ...there, timeout: 120_000 });\n`;
  const helper = `const live = async (name, args = []) => {\n  await deploy(name, args);\n};\n`;
  // As it stood in kinds.mjs: a line of a file the step writes begins as the step's own end does.
  const server = 'repo("box", {\n    "server.js": `createServer((req, res) => {\n}).listen(3000);\\n`,\n  });\n  await deploy("box")';
  const refused = [
    step(short),
    step(short, `deploy("attic", [], { timeout: 60_000 })`),
    step(short, `built("attic", { id: idOf(one), timeout: 200_000 })`),
    ends + step(short, `ends(id(await deployed()), "ready")`),
    helper + step(short, `live("attic")`),
    step(short, server),
  ];
  assert.deepEqual(refused.map((text) => endsBeforeItsDeploy(text).length), refused.map(() => 1));
  const fine = [
    step(""),
    step(", { timeout: 240_000 }"),
    step(short, `visit("attic")`),
    step(short, `built("attic", { id: idOf(one), timeout: 60_000 })`),
    ends + step(", { timeout: 240_000 }", `ends(id(await deployed()), "ready")`),
  ];
  assert.deepEqual(fine.flatMap((text) => endsBeforeItsDeploy(text)), []);
  const read = (folder) => fs.readdirSync(new URL(folder, import.meta.url)).filter((file) => /^[\w-]+\.mjs$/.test(file) && file !== "lib.mjs").map((file) => [file, fs.readFileSync(new URL(`${folder}${file}`, import.meta.url), "utf8")]);
  const shared = new Map(read("./").flatMap(([, text]) => [...waiting(text)]));
  const found = read("./areas/").flatMap(([file, text]) => endsBeforeItsDeploy(text, shared).map((what) => `${file}: ${what}`));
  assert.deepEqual(found, [], "give each more than its longest wait for a deployment, or no limit of its own");
});

/** Names in the one database every area shares that more than one of `areas` ([file, text]) makes, each with who does. */
function madeTwice(areas) {
  const by = new Map();
  for (const [file, text] of areas) {
    for (const [, kind, name] of text.matchAll(/\bCREATE (?:OR REPLACE )?(FUNCTION|SEQUENCE|TABLE|TRIGGER) (\w+)/g)) {
      const made = `${kind.toLowerCase()} ${name}`;
      by.set(made, (by.get(made) ?? new Set()).add(file));
    }
  }
  return [...by].filter(([, files]) => files.size > 1).map(([made, files]) => `${made}: ${[...files].join(", ")}`);
}
test("no two areas make something of one name in the database: they walk side by side", () => {
  // As it stood in drains.mjs and servers.mjs: `function "walk_untold" already exists with same argument types`.
  const drains = "CREATE SEQUENCE walk_untold; CREATE FUNCTION walk_untold() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('walk_untold'); RAISE 'the walk refuses it'; END $$; CREATE TRIGGER walk_untold BEFORE INSERT ON activity";
  const servers = "CREATE FUNCTION walk_untold() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE 'the walk refuses it'; END $$; CREATE TRIGGER walk_untold BEFORE INSERT ON activity";
  assert.deepEqual(madeTwice([["drains.mjs", drains], ["servers.mjs", servers]]), ["function walk_untold: drains.mjs, servers.mjs", "trigger walk_untold: drains.mjs, servers.mjs"]);
  assert.deepEqual(madeTwice([["drains.mjs", drains + drains], ["servers.mjs", servers.replaceAll("walk_untold", "walk_undrained")]]), []);
  const folder = new URL("./areas/", import.meta.url);
  const areas = fs.readdirSync(folder).filter((file) => file.endsWith(".mjs")).map((file) => [file, fs.readFileSync(new URL(file, folder), "utf8")]);
  assert.deepEqual(madeTwice(areas), [], "name it after what this area alone tries");
});
