import assert from "node:assert/strict";
import { test } from "node:test";

import type { Deployment } from "@weft/sdk";

import { servesAt } from "./serves-at.ts";

function deployment(id: string, branch: string, status: Deployment["status"], production = false): Deployment {
  const url = production ? "https://shop.weft.sh" : `https://${branch}--shop.preview.weft.sh`;
  return { id, branch, status, production, url, created_at: 0 };
}

test("production's deployment shows production's address, and older builds of its branch show none", () => {
  const list = [
    deployment("rev_3", "main", "ready", true),
    deployment("rev_2", "main", "ready"),
    deployment("rev_1", "main", "ready"),
  ];
  assert.deepEqual([...servesAt(list)], [["rev_3", "https://shop.weft.sh"]]);
});

test("each branch's newest ready deployment shows its preview address, past a build that is not ready", () => {
  const list = [
    deployment("rev_4", "login", "building"),
    deployment("rev_3", "login", "ready"),
    deployment("rev_2", "login", "ready"),
    deployment("rev_1", "main", "failed"),
  ];
  assert.deepEqual([...servesAt(list)], [["rev_3", "https://login--shop.preview.weft.sh"]]);
});

test("after a roll back, production keeps its address and its branch's newest build shows the preview's", () => {
  const list = [deployment("rev_2", "main", "ready"), deployment("rev_1", "main", "ready", true)];
  assert.deepEqual(
    [...servesAt(list)],
    [
      ["rev_2", "https://main--shop.preview.weft.sh"],
      ["rev_1", "https://shop.weft.sh"],
    ],
  );
});

test("production's build of a promoted preview shows production's address while it is live, and its branch's never", () => {
  const list = (live: boolean) => [
    { ...deployment("rev_2", "login", "ready", live), promoted_from: "rev_1" },
    deployment("rev_1", "login", "ready"),
  ];
  const preview = ["rev_1", "https://login--shop.preview.weft.sh"];
  assert.deepEqual([...servesAt(list(true))], [["rev_2", "https://shop.weft.sh"], preview]);
  assert.deepEqual([...servesAt(list(false))], [preview]);
});

test("a removed preview shows no address, and neither do the deployments removed with it", () => {
  const list = [
    { ...deployment("rev_3", "login", "ready"), removed_at: 9, removed_by: "ada" },
    { ...deployment("rev_2", "login", "ready"), removed_at: 9, removed_by: "ada" },
    deployment("rev_1", "main", "ready", true),
  ];
  assert.deepEqual([...servesAt(list)], [["rev_1", "https://shop.weft.sh"]]);
});

test("production's deployment keeps production's address when it is removed from its branch's", () => {
  const list = [
    { ...deployment("rev_2", "main", "ready"), removed_at: 9, removed_by: "ada" },
    { ...deployment("rev_1", "main", "ready", true), removed_at: 9, removed_by: "ada" },
  ];
  assert.deepEqual([...servesAt(list)], [["rev_1", "https://shop.weft.sh"]]);
});

test("a branch deployed again after its preview was removed shows its address on the new deployment", () => {
  const list = [
    deployment("rev_2", "login", "ready"),
    { ...deployment("rev_1", "login", "ready"), removed_at: 9, removed_by: "ada" },
  ];
  assert.deepEqual([...servesAt(list)], [["rev_2", "https://login--shop.preview.weft.sh"]]);
});
