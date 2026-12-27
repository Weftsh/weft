"use client";

// A project's logs: every process in one stream (its builds, web, workers, crons), secrets already redacted, as
// `weft logs` shows them. The newest lines first come in, oldest at the top; then, while following, whatever is
// printed after the last line read, every two seconds. Pausing holds the view still; resuming catches up. What the
// stream has let go of is in the whole log, on the servers (`whole-log.tsx`). The lines Weft writes to itself for a
// deploy's timeline are left out here, and only here and in a build's output (decision 0224).

import { call, type LogLine, type Project } from "@weft/sdk";
import { Button, Notice, Words } from "@weft/ui";
import { useMemo, useState } from "react";

import { clock } from "./log-clock.ts";
import { firstLines } from "./log-read.ts";
import { OrAgain } from "./old-answer.tsx";
import { withoutProgress } from "./run-timeline.ts";
import { useLog, useNewestInView } from "./use-log.ts";
import { readWithTime } from "./use-operation.ts";
import { at, iso } from "./when.ts";
import { WholeLog } from "./whole-log.tsx";
import { GIVE_UP_MS } from "./within.ts";

/** After the first lines, up to this many more at a time. */
const MORE = "1000";

function Line({ line }: { line: LogLine }) {
  return (
    <li className="grid grid-cols-[auto_auto_minmax(0,1fr)] gap-x-3 px-3 py-0.5 hover:bg-muted/60">
      <time className="text-muted-foreground tabular-nums" dateTime={iso(line.at)} title={at(line.at)}>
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
  const readLog = async (after: number | undefined, signal: AbortSignal) => {
    if (after !== undefined) return call("logs.get", { name, after: String(after), lines: MORE }, { signal });
    // Only this tab and its page's preload make this read. One that never ends is cut short as the tab is left, so that
    // whoever comes back has it made again, and given up for whoever stays.
    const first = await readWithTime("logs.get", firstLines(name), "as-first-drawn", GIVE_UP_MS, signal);
    signal.throwIfAborted();
    return first.data;
  };
  const log = useLog(name, readLog, following);
  const { lines: all, error } = log;
  const lines = useMemo(() => all && withoutProgress(all), [all]);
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
      {error ? (
        <OrAgain of={log} what="the logs">
          <Notice tone="error">{error}</Notice>
        </OrAgain>
      ) : null}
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
