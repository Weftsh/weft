// What a deployment's app wrote to its server's disk (decision 0082), as `weft deployments list` says it: how much,
// where, and why it matters.

import type { DiskWrites } from "@weft/sdk";

import { size } from "./metrics-words.ts";
import { list } from "./running-words.ts";

/** "Writes to its server's disk: 2 files, 9.0 KB, in data/guestbook/ and db.sqlite3". */
export function diskHeadline(writes: DiskWrites): string {
  const files = writes.files === 1 ? "1 file" : `${writes.files} files`;
  const places = writes.places?.length ? `, in ${list(writes.places)}` : "";
  return `Writes to its server's disk: ${files}, ${size(writes.bytes)}${places}`;
}

/** What happens to such files, and where they belong instead. */
export const DISK_WHY =
  "They are lost when it moves to another server or is deployed again, and its replicas on other servers never see them: keep them in a database or the team's bucket.";
