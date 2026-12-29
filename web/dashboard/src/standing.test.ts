import assert from "node:assert/strict";
import { test } from "node:test";

import type { Deployment, Project, Stopped } from "@weft/sdk";

import { standingOf } from "./standing.ts";
import { stopMovesOn } from "./stop-moves-on.ts";

const NOW = Date.UTC(2026, 11, 3, 12, 0, 0);
const HOUR = 3_600_000;

const project: Project = {
  id: "prj_1",
  name: "shop",
  repo: "acme/shop",
  production_branch: "main",
  url: "https://shop.weft.sh",
  created_at: 0,
};

function deployment(branch: string, status: Deployment["status"], commit?: string, hoursAgo = 0): Deployment {
  return { id: `rev_${branch}`, branch, commit, status, production: false, url: "", created_at: NOW - hoursAgo * HOUR };
}

test("a project production serves is live, from the branch and commit it serves, as of when it was built", () => {
  const production = { ...deployment("main", "ready", "1a2b3c4d5e", 2), production: true };
  assert.deepEqual(standingOf({ ...project, production }, NOW), {
    tone: "good",
    state: "Live",
    detail: "main@1a2b3c4 · 2 hours ago",
    since: undefined,
  });
});

test("a live project says what is building or broken since, and nothing of a preview that is fine", () => {
  const production = { ...deployment("main", "ready"), production: true };
  const building = standingOf({ ...project, production, newest: deployment("feature/login", "building") }, NOW);
  assert.deepEqual(building.since, { tone: "busy", text: "Building feature/login" });
  const failed = standingOf({ ...project, production, newest: deployment("main", "failed") }, NOW);
  assert.deepEqual([failed.state, failed.since], ["Live", { tone: "bad", text: "main failed" }]);
  assert.equal(standingOf({ ...project, production, newest: deployment("docs", "ready") }, NOW).since, undefined);
});

test("a project production has never served says so: its first build under way, broken, or only a preview", () => {
  const building = standingOf({ ...project, newest: deployment("main", "building", "abcdef0") }, NOW);
  assert.deepEqual(
    [building.tone, building.state, building.detail],
    ["busy", "Building", "main@abcdef0, its first deploy"],
  );
  const failed = standingOf({ ...project, newest: deployment("main", "failed", undefined, 1) }, NOW);
  assert.deepEqual([failed.tone, failed.state, failed.detail], ["bad", "Failed", "main · 1 hour ago"]);
  const preview = standingOf({ ...project, newest: deployment("docs", "ready") }, NOW);
  assert.deepEqual([preview.tone, preview.state], ["neutral", "Not in production yet"]);
  const skipped = standingOf({ ...project, newest: deployment("docs", "skipped", "abcdef0") }, NOW);
  assert.deepEqual(
    [skipped.tone, skipped.state, skipped.detail],
    ["neutral", "Not in production yet", "docs@abcdef0 was skipped"],
  );
});

test("a live project whose newest push was skipped has nothing to say since: production is as it was", () => {
  const production = { ...deployment("main", "ready"), production: true };
  assert.equal(standingOf({ ...project, production, newest: deployment("docs", "skipped") }, NOW).since, undefined);
});

test("a project never deployed names its repository, the one thing that tells it apart", () => {
  assert.deepEqual(standingOf(project, NOW), { tone: "neutral", state: "Not deployed yet", detail: "acme/shop" });
});

test("a build no server can take says so, and why, rather than building forever", () => {
  const waits = "no server labelled `prod` has 512 MB free (the most free is 0 MB)";
  const first = standingOf({ ...project, newest: { ...deployment("main", "building"), waits } }, NOW);
  assert.deepEqual(first, { tone: "waits", state: "Waiting for a server", detail: waits });
  const production = { ...deployment("main", "ready"), production: true };
  const later = standingOf({ ...project, production, newest: { ...deployment("chat", "building"), waits } }, NOW);
  assert.deepEqual(later.since, { tone: "busy", text: "chat waits for a server" });
});

test("a project taken down says so and why, whatever production was, and nothing of what is under way", () => {
  const production = { ...deployment("main", "ready"), production: true };
  const taken_down = {
    project: "shop",
    team: "team_default",
    by: "check" as const,
    reason: "Google's Web Risk lists https://shop.weft.sh/ for phishing",
    at: NOW,
    said: "taken down by this control plane's reputation check: Google's Web Risk lists https://shop.weft.sh/ for phishing",
  };
  const standing = standingOf({ ...project, production, newest: deployment("fix", "building"), taken_down }, NOW);
  assert.deepEqual(standing, {
    tone: "bad",
    state: "Taken down",
    detail: "Google's Web Risk lists https://shop.weft.sh/ for phishing",
  });
  // Nor of its team's stop.
  const both = standingOf({ ...project, production, stopped: stop("stopping"), taken_down }, NOW);
  assert.deepEqual(both, { tone: "bad", state: "Taken down", detail: taken_down.reason });
});

/** A stop of octocat's, two hours ago. */
const stop = (state: Stopped["state"], starts_with?: string): Stopped => ({
  state,
  by: "octocat",
  at: NOW - 2 * HOUR,
  waits_for: state === "stopping" ? [{ server: "srv_1" }] : [],
  ...(starts_with && { starts_with }),
  said: "shop is stopped",
});

test("a stopped project says so, by whom and since when, whatever it was before", () => {
  const production = { ...deployment("main", "ready"), production: true };
  const before: Partial<Project>[] = [
    { production },
    {},
    { newest: deployment("main", "ready") },
    { newest: deployment("main", "skipped") },
  ];
  for (const was of before) {
    const stopping = standingOf({ ...project, ...was, stopped: stop("stopping") }, NOW);
    const detail = "by octocat · 2 hours ago";
    assert.deepEqual(stopping, { tone: "busy", state: "Stopping", detail, since: undefined });
    const stopped = standingOf({ ...project, ...was, stopped: stop("stopped") }, NOW);
    assert.deepEqual(stopped, { tone: "neutral", state: "Stopped", detail, since: undefined });
  }
  for (const [status, tone, text] of [
    ["building", "busy", "Building main"],
    ["failed", "bad", "main failed"],
  ] as const) {
    const newest = deployment("main", status);
    const said = standingOf({ ...project, newest, stopped: stop("stopped", newest.id) }, NOW);
    assert.deepEqual(
      [said.state, said.since],
      ["Stopped", { tone, text }],
      "what is under way or broken stands beside it",
    );
  }
});

test("a stop is looked at again until every server has ended it, and while a deploy is to start it", () => {
  assert.equal(stopMovesOn(project), false);
  assert.equal(stopMovesOn({ ...project, stopped: stop("stopping") }), true);
  assert.equal(stopMovesOn({ ...project, stopped: stop("stopped") }), false);
  assert.equal(stopMovesOn({ ...project, stopped: stop("stopped", "rev_1") }), true);
});
