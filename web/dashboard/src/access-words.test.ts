import assert from "node:assert/strict";
import { test } from "node:test";

import type { ShareLinkRecord } from "@weft/sdk";

import { bypassTokens, lasting, previewsOpenTo, production, reach, shareLinkLine, shareLinks } from "./access-words.ts";

test("previews say who they let in, in words, leaving share links to their own row", () => {
  assert.deepEqual(previewsOpenTo(["team-members", "share-links", "org:acme"]), [
    "Your team's members",
    "Everyone in the GitHub organisation acme",
  ]);
});

test("a policy that names nobody says only bypass tokens open its previews", () => {
  assert.deepEqual(previewsOpenTo([]), ["Nobody but bypass tokens"]);
  assert.deepEqual(previewsOpenTo(["share-links"]), ["Nobody but bypass tokens"]);
});

test("production says what the CLI says", () => {
  assert.equal(production(false), "Production is public.");
  assert.equal(production(true), "Production asks for sign-in too, and lets in the same people.");
});

test("share links and bypass tokens say how they stand in one line", () => {
  assert.match(shareLinks(false), /^Off: nobody without GitHub/);
  assert.match(shareLinks(true), /^On: /);
  assert.match(bypassTokens(0), /^None yet\./);
  assert.match(bypassTokens(1), /^One opens /);
  assert.match(bypassTokens(3), /^3 open /);
});

const HOUR = 3_600_000;
const NOW = 100 * 24 * HOUR;

function link(branch: string, revoked?: { by: string; at: number }): ShareLinkRecord {
  return {
    id: `shl_${branch}`,
    branch,
    made_by: "octocat",
    made_at: NOW - 2 * HOUR,
    expires_at: NOW + 70 * HOUR,
    ...(revoked ? { revoked_by: revoked.by, revoked_at: revoked.at } : {}),
  };
}

test("the share links row counts the links that still open a preview, never a revoked one", () => {
  const revoked = link("old", { by: "hubot", at: NOW });
  assert.match(shareLinks(true, [revoked]), /^On: a link opens a branch's preview/);
  assert.match(shareLinks(true, [link("a"), revoked]), /^On: one link opens a preview/);
  assert.match(shareLinks(true, [link("a"), link("b"), revoked]), /^On: 2 links open previews/);
  assert.match(shareLinks(false, [link("a")]), /^Off: /);
});

test("each share link says its branch, who made it, and until when or who revoked it, as the CLI does", () => {
  assert.equal(
    shareLinkLine(link("feature/login"), NOW),
    "feature/login · made by octocat 2 hours ago · runs out in 3 days",
  );
  assert.equal(
    shareLinkLine(link("feature/login", { by: "hubot", at: NOW - 4 * 60_000 }), NOW),
    "feature/login · made by octocat 2 hours ago · revoked by hubot 4 minutes ago",
  );
  assert.equal(lasting(NOW + 1, NOW), "1 day");
  assert.equal(lasting(NOW - 1, NOW), "0 days");
});

test("a private project says who reaches it, and where, and that the rows below hold once public, as the CLI does", () => {
  assert.equal(
    reach("api", true),
    "Private: visitors are answered 404, and only the projects in its networks reach it, at http://api.internal. " +
      "The rows below hold once it is public again.",
  );
  assert.equal(reach("api", false), "Public: visitors reach api at its own address, as the rows below let them.");
});
