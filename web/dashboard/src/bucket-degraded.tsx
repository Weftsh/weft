"use client";

// The team's bucket, degraded (decision 0169): the servers it has stopped answering, each by what its agent last said,
// since when and why, as `weft storage show` says them; how long ago by the control plane's own count, not this
// browser's clock against its time. Shown only while a server says so, so it goes once each has
// found the bucket answering again.

import type { BucketUnanswered } from "@weft/sdk";

import { degraded } from "./storage-words.ts";
import { ago, at } from "./when.ts";

export function BucketDegraded({ servers }: { servers: readonly BucketUnanswered[] }) {
  return (
    <div
      role="group"
      aria-label="Servers the bucket does not answer"
      className="grid gap-2 rounded-lg border border-busy/30 bg-busy/10 px-4 py-3 text-sm"
    >
      <p className="font-medium text-busy">{degraded(servers.length)}</p>
      <ul className="grid gap-1">
        {servers.map((s) => (
          <li key={s.server} className="min-w-0 break-words">
            <span className="font-mono">{s.server}</span>{" "}
            <time className="text-muted-foreground" title={at(s.since)}>
              {ago(s.since, s.since + s.for_seconds * 1000)}:
            </time>{" "}
            {s.why}
          </li>
        ))}
      </ul>
    </div>
  );
}
