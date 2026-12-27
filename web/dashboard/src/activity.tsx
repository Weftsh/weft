"use client";

// Who changed what, newest first, as `weft activity` shows it: every change a member, a token or the operator
// made (what it named, never a value), every read that handed out a secret, every request the API refused, with why
// (decision 0190), and every server the autoscaler added or removed, or would have, with why (decision 0029). Each entry is one sentence ("octocat rolled site back"), the same thing done again and again in
// a row is one line, counted, and the operation and path the log keeps are there on hover for whoever wants them.

import type { Activity as Entry } from "@weft/sdk";
import { Badge, Card } from "@weft/ui";

import { refused, runs, said, type Run } from "./activity-words.ts";
import { NotRead } from "./old-answer.tsx";
import { useOperation } from "./use-operation.ts";
import { ago, at } from "./when.ts";

function Row({ run: { entry, times } }: { run: Run<Entry> }) {
  return (
    <li className="grid gap-0.5 px-4 py-2.5 sm:grid-cols-[1fr_auto] sm:items-baseline sm:gap-x-4">
      <p className="min-w-0 text-sm" title={entry.what}>
        <span className="font-medium">{entry.by}</span> {said(entry.what)}
        {times > 1 ? <span className="text-muted-foreground"> ({times} times)</span> : null}
        {entry.done ? null : (
          <> {refused(entry.what) ? <Badge tone="bad">refused</Badge> : <Badge tone="busy">not done</Badge>}</>
        )}
      </p>
      <time className="shrink-0 text-xs text-muted-foreground" title={at(entry.at)}>
        {ago(entry.at)}
      </time>
      {entry.why ? <p className="text-sm text-muted-foreground sm:col-span-2">{entry.why}</p> : null}
    </li>
  );
}

export function Activity() {
  const log = useOperation("activity.list", {});
  if (log.error) return <NotRead read={log} what="the activity log" />;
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
          Nothing yet: every change made here, and every server the autoscaler adds or removes (or would), is written
          here.
        </p>
      </Card>
    );
  }
  return (
    <ol aria-label="Activity" className="divide-y divide-border rounded-lg border border-border bg-card">
      {runs(log.data).map((run, index) => (
        <Row key={`${run.entry.at}-${index}`} run={run} />
      ))}
    </ol>
  );
}
