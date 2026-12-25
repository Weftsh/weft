"use client";

// A deployment's build output, opened on its row (`deployments.tsx`): read whole from its first line, as
// `weft deployments logs` reads it, and followed while the build runs. When the build ends it is read whole once
// more, so the lines it printed last are there (decision 0053). The lines Weft writes to itself for the timeline are left
// out (decision 0224).

import { call, type Deployment, type LogLine } from "@weft/sdk";
import { Notice } from "@weft/ui";
import { useMemo } from "react";

import { clock } from "./log-clock.ts";
import { withoutProgress } from "./run-timeline.ts";
import { useLog, useNewestInView } from "./use-log.ts";
import { at, iso } from "./when.ts";

function Line({ line }: { line: LogLine }) {
  return (
    <li className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 px-3 py-0.5">
      <time className="text-muted-foreground tabular-nums" dateTime={iso(line.at)} title={at(line.at)}>
        {clock(line.at)}
      </time>
      <span className="whitespace-pre-wrap [overflow-wrap:anywhere]">{line.text}</span>
    </li>
  );
}

export function Output({ name, deployment }: { name: string; deployment: Deployment }) {
  const id = deployment.id;
  const building = deployment.status === "building";
  const read = (after: number | undefined, signal: AbortSignal) =>
    call("deployments.logs", after === undefined ? { name, id } : { name, id, after: String(after) }, { signal });
  const { lines: all, error } = useLog(`${id} ${deployment.status}`, read, building);
  const lines = useMemo(() => all && withoutProgress(all), [all]);
  const { box, onScroll } = useNewestInView(lines);
  if (error) return <Notice tone="error">{error}</Notice>;
  if (!lines) {
    return (
      <p aria-busy="true" className="mt-1 text-muted-foreground">
        Reading the build&apos;s output…
      </p>
    );
  }
  if (!lines.length) {
    return (
      <p className="mt-1 text-muted-foreground">
        {building ? "Nothing printed yet." : "No build output is kept for this deployment."}
      </p>
    );
  }
  return (
    // A scrolling region is focusable, so it can be scrolled from the keyboard.
    <div
      ref={box}
      tabIndex={0}
      role="log"
      aria-live="off"
      aria-label={`Build output of ${deployment.branch}`}
      onScroll={onScroll}
      className="mt-1 max-h-80 overflow-auto rounded-md bg-muted py-1 font-mono text-xs leading-5"
    >
      <ol>
        {lines.map((line) => (
          <Line key={line.seq} line={line} />
        ))}
      </ol>
    </div>
  );
}
