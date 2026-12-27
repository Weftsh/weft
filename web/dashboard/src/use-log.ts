"use client";

// A log on the page, as the project's logs and each build's output show one: read once, then, while following,
// whatever was printed after the last line read, every two seconds. Reading again under a new `key` (the build
// has ended, say) reads it whole again.

import type { ApiError, LogLine, LogView } from "@weft/sdk";
import { type UIEvent, useEffect, useLayoutEffect, useRef, useState } from "react";

import { asApiError, mends } from "./api-error.ts";

const EVERY_MS = 2000;
/** Lines kept on the page; older ones scroll away, as a terminal's do. */
const KEEP = 2000;

/** Reads the log: the lines it starts with when `after` is undefined, else those printed after `after`. */
export type ReadLog = (after: number | undefined, signal: AbortSignal) => Promise<LogView>;

export function useLog(key: string, read: ReadLog, following: boolean) {
  const [lines, setLines] = useState<readonly LogLine[]>();
  const [error, setError] = useState<ApiError>();
  /** The first read made last, by number: each `again` makes another. */
  const [round, setRound] = useState(0);
  const [reading, setReading] = useState(true);
  const next = useRef<number>(undefined);
  const reader = useRef(read);
  reader.current = read;

  useEffect(() => {
    const stop = new AbortController();
    next.current = undefined;
    reader.current(undefined, stop.signal).then(
      (view) => {
        next.current = view.next;
        setLines(view.lines);
        setError(undefined);
        setReading(false);
      },
      (thrown: unknown) => {
        if (stop.signal.aborted) return;
        setError(asApiError(thrown));
        setReading(false);
      },
    );
    return () => stop.abort();
  }, [key, round]);

  useEffect(() => {
    if (!following) return;
    const stop = new AbortController();
    let reading = false;
    const more = async () => {
      if (reading || next.current === undefined) return;
      reading = true;
      try {
        const view = await reader.current(next.current, stop.signal);
        next.current = view.next;
        if (view.lines.length) setLines((was) => [...(was ?? []), ...view.lines].slice(-KEEP));
        setError(undefined);
      } catch (thrown) {
        // A read cut short because the page stopped following is no error.
        if (stop.signal.aborted) return;
        setError(asApiError(thrown));
      } finally {
        reading = false;
      }
    };
    const timer = setInterval(more, EVERY_MS);
    return () => {
      clearInterval(timer);
      stop.abort();
    };
  }, [key, following]);

  const again = () => {
    setReading(true);
    setRound((was) => was + 1);
  };
  // Without the first lines nothing is read after them, so only then is there a read to make again by hand.
  return { lines, error: error?.message, again: !lines && error && mends(error) ? again : undefined, reading };
}

/** Keeps a scrolling log's newest line in view as lines arrive, unless the person has scrolled up to read. */
export function useNewestInView(lines: unknown) {
  const box = useRef<HTMLDivElement>(null);
  const atBottom = useRef(true);
  useLayoutEffect(() => {
    const el = box.current;
    if (el && atBottom.current) el.scrollTop = el.scrollHeight;
  }, [lines]);
  const onScroll = (event: UIEvent<HTMLDivElement>) => {
    const el = event.currentTarget;
    atBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
  };
  return { box, onScroll };
}
