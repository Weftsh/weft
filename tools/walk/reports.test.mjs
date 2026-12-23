// What `abuse` writes of the operator's list holds none of what another area has there meanwhile.
import assert from "node:assert/strict";
import { test } from "node:test";
import { activityOf, reportsOf } from "./reports.mjs";

const ours = reportsOf(["lure", "listed"]);
const lure = `  rpt_1  lure (acme)  phishing  reported twice, last 1 min ago
      https://__HOST__/login
      It asks for my bank's password.`;
const down = "  lure (acme), just now: Phishing for a bank's customers";
const list = (reports, takedowns) => `${reports.length === 1 ? "1 report" : `${reports.length} reports`} waiting:\n${reports.join("\n")}\n\nTaken down:\n${takedowns.join("\n")}\nPut one back with \`weft abuse restore <team>/<project>\`.\n`;

test("another area's takedown and report are not in it, wherever they are listed", () => {
  const alone = ours(list([lure], [down]));
  assert.match(alone, /lure \(acme\) {2}phishing/);
  assert.match(alone, /bank's password/);
  assert.match(alone, /Taken down:\n {2}lure/);
  const shop = "  pl-shop (team_places), 2 min ago: walked";
  const other = "  rpt_2  pl-shop (team_places)  spam  reported once, last just now\n      https://__HOST__/\n      lure (acme) said so";
  for (const all of [list([lure, other], [down, shop]), list([other, lure], [shop, down])]) assert.equal(ours(all), alone);
});

test("nor is a heading that is there for another area's alone", () => {
  const shop = "  pl-shop (team_places), 2 min ago: walked";
  const [without] = list([lure], []).split("\n\nTaken down:");
  assert.equal(ours(list([lure], [shop])), ours(`${without}\n\nTake a project down with \`weft abuse takedown\`.\n`));
  assert.equal(ours(`No report is waiting.\n\nTaken down:\n${shop}\n`), ours("No report is waiting, and no project is taken down.\n"));
});

test("nor in its JSON", () => {
  const [a, b] = [{ id: "rpt_1", project: "lure" }, { id: "rpt_2", project: "pl-shop" }];
  assert.equal(ours(JSON.stringify({ reports: [a, b], taken_down: [b] })), ours(JSON.stringify({ reports: [a], taken_down: [] })));
});

test("who was refused reads the same wherever the minute began that the log counts refusals in", () => {
  const by = "2026-12-23 09:50  agent token previews (tok_1) of sc-ada: ";
  const [pull, set, two] = ["env.pull /v1/projects/sc-one/env/values/production", "env.set /v1/projects/sc-one/env/MINE", "projects.get /v1/projects/sc-two"].map((what) => `${by}${what} (refused)`);
  const more = `${by}asked for more (refused)\n    refused more than 5 different operations in a minute`;
  const copied = "2026-12-23 09:51  sc-ada: env.copy_from /v1/projects/sc-one/env/copy-from\n    from sc-two";
  const refusedIn = activityOf(/agent token|sc-ada/, /copy_from/);
  const said = refusedIn([pull, set, two, more, copied].join("\n"));
  assert.equal(said, "agent token previews (tok_1) of sc-ada: refused\nsc-ada: env.copy_from /v1/projects/sc-one/env/copy-from");
  assert.equal(refusedIn([pull, set, more, copied].join("\n")), said);
  assert.equal(refusedIn([set, pull, two, copied].join("\n")), said);
  assert.equal(refusedIn([pull, more, "0s ago   the operator: env.set /v1/projects/shop/env/A (refused)", copied].join("\n")), said, "another's refusal");
});
