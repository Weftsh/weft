"use client";

// The line over a page that still shows its last answers, a second after it was opened: how old they are (`as-it-was.ts`
// has when). It stands in the empty space above the page's title, so nothing moves as it comes and goes.

import { useEffect, useState, useSyncExternalStore } from "react";

import { whenAnswered } from "./answered.ts";
import { asItWas, oldestAt, sayAt } from "./as-it-was.ts";

const none = () => undefined;

export function AsItWas() {
  const [drawnAt] = useState(() => Date.now());
  const due = useSyncExternalStore(whenAnswered, () => sayAt(drawnAt), none);
  const oldest = useSyncExternalStore(whenAnswered, () => oldestAt(drawnAt), none);
  /** The line as it is, and as it was when it came: a screen reader is told that once, and not of a new age. */
  const [line, setLine] = useState<{ now: string; first: string }>();
  if (due === undefined && line) setLine(undefined);
  const said = line !== undefined;
  useEffect(() => {
    if (due === undefined || oldest === undefined) return;
    const say = () => {
      // A timer may be a moment early: the first time it is said, it is as of when it was due.
      const now = asItWas(oldest, said ? Date.now() : Math.max(Date.now(), due));
      setLine((was) => (now ? { now, first: was?.first ?? now } : undefined));
    };
    // Once said it stays while an old answer is waited for, also one not late yet.
    const timer = setTimeout(say, said ? 0 : due - Date.now());
    const every = said ? setInterval(say, 60_000) : undefined;
    return () => {
      clearTimeout(timer);
      clearInterval(every);
    };
  }, [due, oldest, said]);
  return (
    <>
      <div role="status" className="sr-only">
        {line?.first}
      </div>
      {line ? (
        // Closer set on a phone: in a wide font "59 minutes ago" would run into the page's margin.
        <div
          aria-hidden="true"
          className="absolute inset-x-4 top-2 text-xs tracking-tight whitespace-nowrap text-muted-foreground sm:tracking-normal"
        >
          {line.now}
        </div>
      ) : null}
    </>
  );
}
