"use client";

// What a page that repeats its reads says of one that is late or failed: over the last answer, that it is old and when
// it came, so a list from a quarter of an hour ago is never taken for how things are now; in place of a first answer,
// that it is slow to come.

import { Notice, Words } from "@weft/ui";
import { useEffect, useState } from "react";

import { stamp } from "./stamp.ts";
import { useNow } from "./use-now.ts";
import type { Read } from "./use-operation.ts";

/** How long a read is on its way before the page says that the answer is slow to come. */
export const SLOW_MS = 10_000;

export const CONTROL_PLANE_SLOW = "The control plane is slow to answer.";

/** How the newest read of something is going, while nothing has answered it. */
export interface Unanswered {
  /** Why it failed. */
  readonly error?: string | undefined;
  /** What is slow to answer, in a sentence. */
  readonly slow?: string | undefined;
  /** When the last answer came, where one is shown. */
  readonly at?: number | undefined;
}

/** How a read of the control plane is going. */
export function useUnanswered({ since, error, last }: Read<unknown>): Unanswered {
  // The wait that has lasted `SLOW_MS`, by when it began: another one is not late yet.
  const [late, setLate] = useState<number>();
  useEffect(() => {
    if (since === undefined) return;
    const timer = setTimeout(() => setLate(since), since + SLOW_MS - Date.now());
    return () => clearTimeout(timer);
  }, [since]);
  const slow = since !== undefined && late === since ? CONTROL_PLANE_SLOW : undefined;
  return { error: error?.message, slow, at: last?.at };
}

/** Whether what stands under a read's answer waits for it no longer: it answered, was refused, or is so late that the
 * page says so. */
export function isIn({ last }: Read<unknown>, { error, slow }: Unanswered): boolean {
  return (last ?? error ?? slow) !== undefined;
}

/** Why the newest read has not answered, in words. */
const why = ({ error, slow }: Unanswered) => error ?? slow;

/** Whether what is shown is not what the newest read says. */
export function isOld(read: Unanswered): boolean {
  return why(read) !== undefined;
}

interface OldProps {
  of: Unanswered;
  /** What it is the answer to: "This list is". */
  what: string;
  /** What the page says above this already: the same reason is not said twice, only a time that is not the same. */
  above?: readonly Unanswered[];
}

/** The lines over an answer whose newest read failed or is late; nothing while reads answer. */
export function Old({ of, what, above = [] }: OldProps) {
  const now = useNow(60_000);
  const reason = why(of);
  if (reason === undefined) return null;
  const at = (answer: Unanswered) => (answer.at === undefined ? undefined : stamp(answer.at, now));
  const time = at(of);
  const line = time === undefined ? undefined : `${what} old: last read at ${time}.`;
  const said = above.filter((other) => why(other) === reason);
  if (said.length > 0) {
    if (line === undefined || said.some((other) => at(other) === time)) return null;
    return <p className="text-sm text-muted-foreground">{line}</p>;
  }
  return (
    <Notice tone={of.error === undefined ? "note" : "error"}>
      <p>
        <Words text={reason} />
      </p>
      {line ? <p>{line}</p> : null}
    </Notice>
  );
}

/** What stands where a first answer will: what is loading, and, once it is late, what it waits for. */
export function Coming({ what, slow }: { what: string; slow?: string | undefined }) {
  return (
    <p aria-busy="true" className="text-sm text-muted-foreground">
      Loading {what}… <span role="status">{slow}</span>
    </p>
  );
}
