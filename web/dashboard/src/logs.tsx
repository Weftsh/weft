"use client";

// A project's logs: every process in one stream (its builds, web, workers, crons), secrets already redacted, as
// `weft logs` shows them. The newest lines first come in, oldest at the top; then, while following, whatever is
// printed after the last line read, every two seconds. Pausing holds the view still; resuming catches up. What the
// stream has let go of is in the whole log, on the servers (`whole-log.tsx`).

import { call, type LogLine, type Project } from "@weft/sdk";
import { Button, Notice, Words } from "@weft/ui";
import { useState } from "react";

import { useLog, useNewestInView } from "./use-log.ts";
import { at, clock } from "./when.ts";
import { WholeLog } from "./whole-log.tsx";

/** The newest lines the page starts with; then up to this many more at a time. */
const FIRST = "200";
const MORE = "1000";

function Line({ line }: { line: LogLine }) {
  return (
    <li className="grid grid-cols-[auto_auto_minmax(0,1fr)] gap-x-3 px-3 py-0.5 hover:bg-muted/60">
      <time
        className="text-muted-foreground tabular-nums"
        dateTime={new Date(line.at).toISOString()}
        title={at(line.at)}
      >
        {clock(line.at)}
      </time>
      <span className="text-accent" title={`revision ${line.revision}`}>
        {line.process}
      </span>
      <span className="whitespace-pre-wrap [overflow-wrap:anywhere]">{line.text}</span>
    </li>
  );
}

export function Logs({ project }: { project: Project }) {
  const [following, setFollowing] = useState(true);
  const name = project.name;
  const read = (after: number | undefined, signal: AbortSignal) =>
    after === undefined
      ? call("logs.get", { name, lines: FIRST }, { signal })
      : call("logs.get", { name, after: String(after), lines: MORE }, { signal });
  const { lines, error } = useLog(name, read, following);
  const { box, onScroll } = useNewestInView(lines);

  return (
    <section aria-labelledby="logs-heading" className="grid gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="logs-heading" className="text-base font-semibold">
          Logs
        </h2>
        <div className="flex flex-wrap items-center gap-3">
          <WholeLog name={name} />
          <p role="status" className="text-sm text-muted-foreground">
            {following ? "Following new lines" : "Paused: new lines wait until you resume"}
          </p>
          <Button variant="secondary" size="sm" onClick={() => setFollowing((was) => !was)}>
            {following ? "Pause" : "Resume"}
          </Button>
        </div>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {!lines && !error ? (
        <p aria-busy="true" className="text-sm text-muted-foreground">
          Loading logs…
        </p>
      ) : null}
      {lines?.length === 0 ? (
        <p className="rounded-lg border border-border bg-card p-4 text-sm">
          <Words
            text={`Nothing printed yet. ${project.name}'s builds and processes write here as they run; \`weft logs ${project.name}\` reads the same stream.`}
          />
        </p>
      ) : null}
      {lines?.length ? (
        // A scrolling region is focusable, so it can be scrolled from the keyboard.
        <div
          ref={box}
          tabIndex={0}
          role="log"
          aria-live="off"
          aria-label={`${project.name}'s log`}
          onScroll={onScroll}
          className="max-h-[60vh] overflow-auto rounded-lg border border-border bg-card py-2 font-mono text-xs leading-5"
        >
          <ol aria-label="Log lines">
            {lines.map((line) => (
              <Line key={line.seq} line={line} />
            ))}
          </ol>
        </div>
      ) : null}
    </section>
  );
}
