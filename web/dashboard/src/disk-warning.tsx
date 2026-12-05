"use client";

// The warning on a deployment's row when its app keeps files on its server's disk (decision 0082): the PRD's rule that
// apps are stateless, said where it is broken, with where the files are and where they belong instead. Its code loads
// only for a row that has one, and nothing stands in for it meanwhile.

import type { DiskWrites } from "@weft/sdk";

import { DISK_WHY, diskHeadline } from "./disk-words.ts";

export function DiskWarning({ writes }: { writes: DiskWrites }) {
  return (
    <p className="text-sm">
      <span className="font-medium text-busy">{diskHeadline(writes)}.</span>{" "}
      <span className="text-muted-foreground">{DISK_WHY}</span>
    </p>
  );
}
