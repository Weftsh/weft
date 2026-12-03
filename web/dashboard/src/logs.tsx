"use client";

// A project's logs: every process in one stream (its builds, web, workers, crons), secrets already redacted, as
// `weft logs` shows them. The newest lines first come in, oldest at the top; then, while following, whatever is
// printed after the last line read, every two seconds. Pausing holds the view still; resuming catches up.

import { call, type LogLine, type Project } from "@weft/sdk";
import { Button, Notice, Words } from "@weft/ui";
import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { asApiError } from "./use-operation.ts";
import { at, clock } from "./when.ts";

const FIRST = 200;
const EVERY_MS = 2000;
/** Lines kept on the page; older ones scroll away, as a terminal's do. */
const KEEP = 2000;

function useLog(name: string, following: boolean) {
  const [lines, setLines] = useState<readonly LogLine[]>();
  const [error, setError] = useState<string>();
  const next = useRef<number>(undefined);

  useEffect(() => {
    const stop = new AbortController();
    call("logs.get", { name, lines: String(FIRST) }, { signal: stop.signal }).then(
      (view) => {
        next.current = view.next;
        setLines(view.lines);
      },
      (thrown: unknown) => stop.signal.aborted || setError(asApiError(thrown).message),
    );
    return () => stop.abort();
  }, [name]);

  useEffect(() => {
    if (!following) return;
    const stop = new AbortController();
    let reading = false;
    const read = async () => {
      if (reading || next.current === undefined) return;
      reading = true;
      try {
        const after = String(next.current);
        const view = await call("logs.get", { name, after, lines: "1000" }, { signal: stop.signal });
        next.current = view.next;
        if (view.lines.length) setLines((was) => [...(was ?? []), ...view.lines].slice(-KEEP));
        setError(undefined);
      } catch (thrown) {
        if (!stop.signal.aborted) setError(asApiError(thrown).message);
      } finally {
        reading = false;
      }
    };
    const timer = setInterval(read, EVERY_MS);
    return () => {
      clearInterval(timer);
      stop.abort();
    };
  }, [name, following]);

  return { lines, error };
}

function Line({ line }: { line: LogLine }) {
  return (
    <li className="grid grid-cols-[auto_auto_minmax(0,1fr)] gap-x-3 px-3 py-0.5 hover:bg-muted/60">
      <time className="text-muted-foreground tabular-nums" dateTime={new Date(line.at).toISOString()} title={at(line.at)}>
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
  const { lines, error } = useLog(project.name, following);
  const box = useRef<HTMLDivElement>(null);
  const atBottom = useRef(true);

  // Keep the newest line in view, unless the person has scrolled up to read.
  useLayoutEffect(() => {
    const el = box.current;
    if (el && atBottom.current) el.scrollTop = el.scrollHeight;
  }, [lines]);

  return (
    <section aria-labelledby="logs-heading" className="grid gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="logs-heading" className="text-base font-semibold">
          Logs
        </h2>
        <div className="flex items-center gap-3">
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
          onScroll={(event) => {
            const el = event.currentTarget;
            atBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
          }}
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
