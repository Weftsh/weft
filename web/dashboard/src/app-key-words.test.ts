import assert from "node:assert/strict";
import { test } from "node:test";

import type { AppKey, AppKeyRotated } from "@weft/sdk";

import { afterRotation, keyStanding } from "./app-key-words.ts";

const NOW = Date.UTC(2026, 11, 12, 12);
const fresh: AppKey = { project: "shop", rotations: 0, production_holds_it: true };

test("a key never rotated says so, and that production holds it", () => {
  assert.equal(keyStanding(fresh, NOW), "Never rotated. Production holds the key now in use.");
});

test("a rotated key says who rotated it and when", () => {
  const key = { ...fresh, rotations: 1, rotated_by: "octocat", rotated_at: NOW - 120_000 };
  assert.equal(keyStanding(key, NOW), "Rotated by octocat 2 minutes ago. Production holds the key now in use.");
});

test("production holding a key rotated since says its app's calls are refused until it is deployed again", () => {
  const key = { ...fresh, rotations: 1, rotated_by: "octocat", rotated_at: NOW, production_holds_it: false };
  assert.match(keyStanding(key, NOW), /^Rotated by octocat just now\. Production holds a key rotated since/);
  assert.match(keyStanding(key, NOW), /until production is deployed again\.$/);
});

test("production serving a preview says so and names the command that ends it, however often the key was rotated", () => {
  const serves = { ...fresh, production_holds_it: false, production_serves_preview: "rev_5" };
  const once = { ...serves, rotations: 1, rotated_by: "octocat", rotated_at: NOW };
  for (const [key, rotated] of [
    [serves, "Never rotated."],
    [once, "Rotated by octocat just now."],
  ] as const) {
    const said = keyStanding(key, NOW);
    assert.ok(said.startsWith(`${rotated} Production serves rev_5, made as a preview, which holds`), said);
    assert.ok(said.endsWith("Run weft promote shop rev_5"), said);
  }
});

test("a project whose production serves nothing says its first deploy is given the key", () => {
  const { production_holds_it: _held, ...key } = fresh;
  assert.equal(
    keyStanding(key, NOW),
    "Never rotated. Production serves nothing yet: its first deploy is given the key now in use.",
  );
});

const rotated: AppKeyRotated = {
  key: { project: "shop", rotations: 1, rotated_by: "octocat", rotated_at: NOW, production_holds_it: false },
  redeploys: [
    {
      environment: "production",
      branch: "main",
      commit: "0123456789abcdef0123456789abcdef01234567",
      deployment: "dpl_2",
      url: "https://shop.weft.app",
    },
  ],
};

test("a rotation says the old key is refused and production is deployed again", () => {
  assert.equal(
    afterRotation(rotated),
    "Rotated shop's production key: the old key is refused from now on.\nDeploying production again so its app is given the new key.\nJobs already queued are still delivered.",
  );
});

test("a rotation that deployed nothing says why, and that production's app is refused until it is", () => {
  const why = "Production was deployed without a commit (from a folder, say), so it cannot be built again from here";
  const kept = { ...rotated, redeploys: [], kept: [why] };
  assert.equal(
    afterRotation(kept),
    `Rotated shop's production key: the old key is refused from now on.\n${why}.\nUntil production is deployed again, shop's app's key is refused.\nJobs already queued are still delivered.`,
  );
});

test("a rotation of a project whose production serves nothing deploys nothing and refuses nothing more", () => {
  const { production_holds_it: _held, ...key } = rotated.key;
  assert.equal(
    afterRotation({ key, redeploys: [] }),
    "Rotated shop's production key: the old key is refused from now on.\nJobs already queued are still delivered.",
  );
});
