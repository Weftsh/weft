// What the CLI says of the team's bucket (`weft storage`), so the page and the terminal say the same.

import type { StorageView } from "@weft/sdk";

/** Where in the bucket Weft keeps its objects: `acme-weft/weft/`, or the whole bucket. */
export function place(bucket: Pick<StorageView, "bucket" | "prefix">): string {
  return bucket.prefix ? `${bucket.bucket}/${bucket.prefix}/` : `${bucket.bucket} (the whole bucket)`;
}

export function connected(bucket: StorageView): string {
  return `Connected ${place(bucket)}: writing, reading and deleting all worked. Servers keep each build they make there from now on.`;
}

/** What the section's heading says under it: where builds are kept, and what that buys. */
export function kept(bucket: StorageView | null | undefined): string {
  if (!bucket) {
    return "Builds stay on the server that made them, so an app that moves is built again, and apps have nowhere but their server's disk to keep files. Keep both in your own S3-compatible bucket instead.";
  }
  return `Servers keep their builds in ${place(bucket)}, so an app moves to another server without building again.`;
}

export const DISCONNECTED =
  "Disconnected the bucket: servers keep new builds on their own disk. What is in it stays there.";

/** What the CLI says above the servers the bucket has stopped answering (decision 0169). */
export function degraded(count: number): string {
  const servers = count === 1 ? "one of the team's servers" : `${count} of the team's servers`;
  return `Degraded: the bucket stopped answering ${servers}. Builds made there wait on its disk and are sent once it answers.`;
}
