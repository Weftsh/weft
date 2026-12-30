import assert from "node:assert/strict";
import { test } from "node:test";

import { type OperationId, OPERATIONS, OPERATOR_ROUTES, type Route, ROUTES, TOKEN_ROUTES } from "@weft/sdk";

import { named, refused, runs, said, unsaid } from "./activity-words.ts";

/** What the log keeps for an operation: its id and its route with the names filled in. */
function logged(id: OperationId, names: Record<string, string> = {}): string {
  const path = OPERATIONS[id].path.replace(/\{(\w+)\}/g, (_, name: string) => encodeURIComponent(names[name] ?? ""));
  return `${id} ${path}`;
}

test("an entry reads as a sentence, with the names its path gives", () => {
  assert.equal(said(logged("projects.rollback", { name: "site" })), "rolled site back");
  assert.equal(said(logged("env.set", { name: "shop", key: "GREETING" })), "set GREETING on shop");
  assert.equal(said(logged("deployments.promote", { name: "site", id: "rev_1" })), "promoted a deployment of site");
  assert.equal(
    said(logged("domains.remove", { name: "shop", domain: "www.shop.test" })),
    "removed www.shop.test from shop",
  );
  assert.equal(said(logged("projects.stop", { name: "shop" })), "stopped shop");
  assert.equal(said(logged("projects.start", { name: "shop" })), "started shop");
  assert.equal(said(logged("members.add")), "added a member");
  assert.equal(said(logged("networks.create")), "made a private network");
  assert.equal(
    said(logged("networks.remove", { network: "shop", project: "web" })),
    "took web out of the network shop",
  );
  assert.equal(said(logged("marketplace.provision")), "provisioned a marketplace service");
  assert.equal(
    said(logged("marketplace.link", { service: "shop-db", project: "shop" })),
    "linked shop to the marketplace service shop-db",
  );
  assert.equal(said(logged("alerts.settings.update")), "changed the team's uptime mail defaults");
});

test("a read that hands out a secret reads as one, and a refusal or a dry run as what was asked", () => {
  assert.equal(
    said(logged("env.pull", { name: "shop", environment: "production" })),
    "read shop's production variables",
  );
  assert.equal(said(logged("servers.install_script", { id: "srv_a" })), "read srv_a's install script");
  const asked = logged("projects.rollback", { name: "site" });
  assert.equal(said(`${asked} (refused)`), "rolled site back");
  assert.equal(said(`${asked} (dry run, not done)`), "rolled site back");
  assert.ok(refused(`${asked} (refused)`));
  assert.ok(!refused(`${asked} (dry run, not done)`) && !refused(asked));
});

test("a delete that waits for a last backup is not said to have deleted anything", () => {
  const asked = logged("marketplace.delete", { service: "shop-db" });
  assert.equal(said(asked), "deleted the marketplace service shop-db");
  assert.equal(
    said(`${asked} (began its last backup, not deleted yet)`),
    "began the last backup of shop-db, which is deleted once that is complete",
  );
  assert.equal(
    said(`${asked} (its last backup is under way, not deleted yet)`),
    "asked for shop-db to be deleted, whose last backup is under way",
  );
});

test("every operation that changes something has its words", () => {
  assert.deepEqual(unsaid(), []);
});

test("every operation's words read whole with only the names its route gives", () => {
  const routes: Record<string, Route> = {
    ...ROUTES,
    ...OPERATOR_ROUTES,
    ...TOKEN_ROUTES,
  };
  for (const [id, asked] of Object.entries(routes)) {
    const [method, route = ""] = asked.split(" ");
    if (method === "GET") continue;
    const path = route.replace(/\{(\w+)\}/g, (_, name: string) => `the-${name}`);
    const words = said(`${id} ${path}`);
    assert.ok(!words.includes("undefined") && words !== `${id} ${path}`, `${id} reads "${words}"`);
  }
});

test("what the autoscaler wrote, or anything else it cannot read, passes through as written", () => {
  assert.equal(said("would add a server in hetzner"), "would add a server in hetzner");
  assert.equal(said("env.set /somewhere/else"), "env.set /somewhere/else");
});

test("a path matches its route only part for part, and its names are decoded", () => {
  const route = OPERATIONS["servers.destroy"].path;
  assert.deepEqual(named(route, route.replace("{id}", "srv_a")), { id: "srv_a" });
  assert.equal(named(route, `${route.replace("{id}", "srv_a")}/install`), undefined);
  assert.deepEqual(named("/p/{name}/d/{domain}", "/p/a/d/x%2Ey"), { name: "a", domain: "x.y" });
});

test("the same thing done again and again in a row is one entry, counted", () => {
  const entry = (by: string, what: string) => ({ by, what, why: "", done: true, at: 0 });
  const grouped = runs([entry("a", "x"), entry("a", "x"), entry("b", "x"), entry("a", "x")]);
  assert.deepEqual(
    grouped.map((run) => [run.entry.by, run.times]),
    [
      ["a", 2],
      ["b", 1],
      ["a", 1],
    ],
  );
});

test("a path nobody can decode reads as it is written, and never throws", () => {
  const takedown = OPERATIONS["abuse.takedown"].path.replace(/\{\w+\}/, "%FF");
  assert.equal(said(`abuse.takedown ${takedown} (refused)`), "took %FF down");
  const routes: Record<string, Route> = {
    ...ROUTES,
    ...OPERATOR_ROUTES,
    ...TOKEN_ROUTES,
  };
  for (const [id, asked] of Object.entries(routes)) {
    const [, route = ""] = asked.split(" ");
    for (const odd of ["%FF", "%ZZ", "%", "%2", "%C3", "", "{}", "\u202e", "__proto__"]) {
      said(`${id} ${route.replace(/\{(\w+)\}/g, () => odd)} (refused)`);
    }
  }
});
