"use client";

// Who changed what, newest first, as `weft activity` shows it: every change a member, a token or the operator
// made (the operation and what it named, never a value), and every server the autoscaler added or removed, or
// would have, with why (decision 0029).

import type { Activity as Entry } from "@weft/sdk";
import { Badge, Card, Notice } from "@weft/ui";

import { useOperation } from "./use-operation.ts";
import { ago, at } from "./when.ts";

function Row({ entry }: { entry: Entry }) {
  return (
    <li className="grid gap-1 px-4 py-3">
      <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
        <span className="font-medium">{entry.by}</span>
        <span className="break-all font-mono text-xs">{entry.what}</span>
        {entry.done ? null : <Badge tone="busy">not done</Badge>}
      </p>
      {entry.why ? <p className="text-sm text-muted-foreground">{entry.why}</p> : null}
      <p className="text-xs text-muted-foreground">
        <span title={at(entry.at)}>{ago(entry.at)}</span>
      </p>
    </li>
  );
}

export function Activity() {
  const log = useOperation("activity.list", {});
  if (log.error) return <Notice tone="error">{log.error.message}</Notice>;
  if (!log.data) {
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading the activity log…
      </p>
    );
  }
  if (log.data.length === 0) {
    return (
      <Card>
        <p className="text-sm">
          Nothing yet: every change made here, and every server the autoscaler adds or removes (or would), is
          written here.
        </p>
      </Card>
    );
  }
  return (
    <ol aria-label="Activity" className="divide-y divide-border rounded-lg border border-border bg-card">
      {log.data.map((entry, index) => (
        <Row key={`${entry.at}-${index}`} entry={entry} />
      ))}
    </ol>
  );
}
