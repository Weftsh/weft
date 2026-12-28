// What a list is sorted by may be made up for the run: a transcript has it in the order of what it holds.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test, { after } from "node:test";

// A folder of this run alone, as `browser.test.mjs` has: one with a name may be another user's.
const out = fs.mkdtempSync(path.join(os.tmpdir(), "walk-send-"));
after(() => fs.rmSync(out, { recursive: true, force: true }));
Object.assign(process.env, { WALK_OUT: path.join(out, "walk"), WEFT_E2E: path.join(out, "e2e") });
const { api, shownBody, weft } = await import("./send.mjs");
const { Client } = await import("./over-http.mjs");
const { normalise } = await import("./normalise.mjs");
/** The same answer from two runs, whose ids were made up in another order. */
const alike = (one, other) => assert.equal(normalise(shownBody(one, 8000)), normalise(shownBody(other, 8000)));
const [LOW, HIGH] = ["2b4y8vtjqq568r2e", "x1yepgqjvp1yy5d9"];

test("webhooks listed in the order of their ids read the same from one run to the next", () => {
  const hook = (id, url) => ({ id: `whook_${id}`, url: `https://hooks.walk.example/${url}`, events: ["deploy.started", "deploy.failed"], enabled: true });
  alike(JSON.stringify([hook(LOW, "a"), hook(HIGH, "b")]), JSON.stringify([hook(LOW, "b"), hook(HIGH, "a")]));
  alike(JSON.stringify({ webhooks: [hook(LOW, "a"), hook(HIGH, "b")] }, null, 2), JSON.stringify({ webhooks: [hook(LOW, "b"), hook(HIGH, "a")] }, null, 2));
});
test("an answer reads the same whether or not its list had to be put in order: its spacing stays", () => {
  const hook = (id, url) => ({ id: `whook_${id}`, url });
  for (const [indent, end] of [[undefined, ""], [2, "\n"], [1, ""]]) {
    const listed = (...hooks) => JSON.stringify(hooks, null, indent) + end;
    alike(listed(hook(LOW, "a"), hook(HIGH, "b")), listed(hook(LOW, "b"), hook(HIGH, "a")));
  }
});
test("a table's servers, each with the lines under it, read the same, and what stands around them stays", () => {
  const server = (id, n, ...under) => [`srv_${id}  0.0.0  online  ${n}s ago     127.0.0.${n}  0/8192 MB`, ...under.map((line) => `      ${line}`)].join("\n");
  const table = (...servers) => `ID                    AGENT  STATUS  LAST SEEN\n${servers.join("\n")}\n\n2 servers\n`;
  const [first, second] = [["shop; 1 running", "drained: no"], ["room for 16 more productions"]];
  alike(table(server(LOW, 1, ...first), server(HIGH, 2, ...second)), table(server(LOW, 2, ...second), server(HIGH, 1, ...first)));
  assert.equal(
    normalise(shownBody(table(server(HIGH, 2, ...second), server(LOW, 1, ...first)), 8000)),
    normalise(shownBody(table(server(HIGH, 1, ...first), server(LOW, 2, ...second)), 8000)),
  );
  assert.match(shownBody(table(server(HIGH, 2, ...second), server(LOW, 1, ...first)), 8000), /127\.0\.0\.1 .*\n +shop; 1 running\n +drained: no\n +srv_\w+ .*127\.0\.0\.2 .*\n +room for 16 more productions\n\n +2 servers$/);
});
test("a server's apps, in the order of their projects' ids, read the same, and what it has room for is no list", () => {
  const under = (...apps) => `srv_${LOW}  0.0.0  online\n      ${apps.join(", ")}; 2 running, 1 idle; room for 32 more projects' previews, and no production\n`;
  alike(under("shop previews", "first", "page"), under("page", "shop previews", "first"));
  assert.match(shownBody(under("shop previews", "first"), 8000), /first, shop previews; 2 running, 1 idle; room for 32 more projects' previews, and no production/);
  const json = (...apps) => JSON.stringify([{ id: `srv_${LOW}`, apps: apps.map((project) => ({ project, environment: "production" })) }]);
  alike(json("shop", "first"), json("first", "shop"));
});
test("a list whose order says something keeps it: deployments, a webhook's deliveries, words", () => {
  const revisions = JSON.stringify([{ id: `rev_${HIGH}`, branch: "main" }, { id: `rev_${LOW}`, branch: "idea" }]);
  assert.ok(shownBody(revisions, 8000).indexOf("main") < shownBody(revisions, 8000).indexOf("idea"));
  const deliveries = '[{"id": 9, "event": "deploy.succeeded"}, {"id": 8, "event": "deploy.failed"}]';
  assert.equal(shownBody(deliveries, 8000), `  ${deliveries}`);
  assert.equal(shownBody("zebra\napple\n", 8000), "  zebra\n  apple");
});
test("a project that two areas make in the operator's team is refused with whose it is, however it is made", async () => {
  fs.mkdirSync(path.join(out, "e2e/walk"), { recursive: true });
  fs.writeFileSync(path.join(out, "e2e/token"), "the-operators\n");
  const was = process.argv[1];
  // Nothing answers at the control plane here and there is no `weft`: what is not refused gets as far as that.
  const said = async (area, making) => {
    process.argv[1] = `/walk/areas/${area}.mjs`;
    try {
      return await making().then((answer) => String(answer?.all), (error) => error.message);
    } finally {
      process.argv[1] = was;
    }
  };
  const refused = /^a project called tardy is another area's: freeze\.mjs makes it, and so does networks\.mjs$/;
  const create = (options) => () => weft("--json projects create tardy --repo acme/tardy", options);
  assert.doesNotMatch(await said("freeze", create()), /another area's/);
  assert.doesNotMatch(await said("freeze", create()), /another area's/, "its own again");
  assert.match(await said("networks", create()), refused);
  assert.match(await said("networks", () => weft(["projects", "create", "tardy", "--repo", "acme/tardy"])), refused);
  assert.match(await said("networks", async () => api("POST", "/v1/projects", { body: { name: "tardy", repo: "acme/tardy" } })), refused);
  assert.match(await said("networks", () => new Client("the-operators", "the operator").call("create_project", { name: "tardy", repo: "acme/tardy" })), refused);
  // Another team, a control plane of an area's own, and what makes none.
  for (const making of [create({ token: "ada's" }), create({ api: "http://127.0.0.1:9" }), () => weft("projects get tardy"), () => weft("projects create")]) assert.doesNotMatch(await said("networks", making), /another area's/);
});
