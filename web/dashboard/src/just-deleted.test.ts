import assert from "node:assert/strict";
import { test } from "node:test";

import { deletedWords, leaveDeleted, takeDeleted } from "./just-deleted.ts";

function tab() {
  const kept = new Map<string, string>();
  return {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => void kept.set(key, value),
    removeItem: (key: string) => void kept.delete(key),
  };
}

test("a deleted project is said once, with each domain that still points at it", () => {
  const storage = tab();
  leaveDeleted(storage, { name: "shop", domains: ["shop.com", "www.shop.com"] });
  const gone = takeDeleted(storage);
  assert.ok(gone);
  assert.equal(
    deletedWords(gone),
    "Deleted shop. Its deployments, variables and domains are gone, its apps stop within seconds, and its servers get their memory back. Builds, caches and files it kept in a bucket of the team's own stay there.\nshop.com pointed at it: remove its DNS record.\nwww.shop.com pointed at it: remove its DNS record.",
  );
  assert.equal(takeDeleted(storage), undefined);
});

test("a browser that keeps nothing deletes all the same, and says nothing", () => {
  const refused = () => {
    throw new Error("storage is off");
  };
  leaveDeleted({ setItem: refused }, { name: "shop", domains: [] });
  assert.equal(takeDeleted({ getItem: refused, removeItem: refused }), undefined);
  assert.equal(takeDeleted(undefined), undefined);
  assert.equal(takeDeleted(tab()), undefined);
});
