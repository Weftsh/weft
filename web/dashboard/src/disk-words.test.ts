import assert from "node:assert/strict";
import { test } from "node:test";

import { DISK_WHY, diskHeadline } from "./disk-words.ts";

test("says how many files an app wrote to its server's disk, their size and where they are", () => {
  const writes = { files: 2, bytes: 8213, places: ["data/guestbook/", "db.sqlite3"] };
  assert.equal(diskHeadline(writes), "Writes to its server's disk: 2 files, 8.0 KB, in data/guestbook/ and db.sqlite3");
  assert.equal(diskHeadline({ files: 1, bytes: 5 }), "Writes to its server's disk: 1 file, 5 B");
});

test("says what is lost and where such files belong instead", () => {
  assert.match(DISK_WHY, /lost when it moves to another server or is deployed again/);
  assert.match(DISK_WHY, /a database or the team's bucket/);
});
