"use client";

// What a page that repeats its reads says of one that is late or failed: over the last answer, that it is old and when
// it came, so a list from a quarter of an hour ago is never taken for how things are now; in place of a first answer,
// that it is slow to come. And what any page says where its own read failed: why, with a button beside it that makes the
// read again in place, so that nobody has to think of reloading the page. A refusal that another try cannot mend
// (`mends`) has no button.

import { Button, Notice, Words } from "@weft/ui";
import { type ReactNode, useEffect, useState } from "react";

import { mends } from "./api-error.ts";
import { stamp } from "./stamp.ts";
import { useNow } from "./use-now.ts";
import type { Read } from "./use-operation.ts";

/** How long a read is on its way before the page says that the answer is slow to come. */
export const SLOW_MS = 10_000;

export const CONTROL_PLANE_SLOW = "The control plane is slow to answer.";

/** How the newest read of something is going, while nothing has answered it. */
export interface Unanswered extends Again {
  /** Why it failed. */
  readonly error?: string | undefined;
  /** What is slow to answer, in a sentence. */
  readonly slow?: string | undefined;
  /** When the last answer came, where one is shown. */
  readonly at?: number | undefined;
}

/** How a read of the control plane is going. */
export function useUnanswered(read: Read<unknown>): Unanswered {
  const { since, error, last } = read;
  // The wait that has lasted `SLOW_MS`, by when it began: another one is not late yet.
  const [late, setLate] = useState<number>();
  useEffect(() => {
    if (since === undefined) return;
    const timer = setTimeout(() => setLate(since), since + SLOW_MS - Date.now());
    return () => clearTimeout(timer);
  }, [since]);
  const slow = since !== undefined && late === since ? CONTROL_PLANE_SLOW : undefined;
  return { error: error?.message, slow, at: last?.at, ...againOf(read) };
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
  /** What to call the read ("the servers"), where it is the page's own: one that failed can then be made again here. */
  reads?: string;
  /** What the page says above this already: the same reason is not said twice, only a time that is not the same. */
  above?: readonly Unanswered[];
}

/** The lines over an answer whose newest read failed or is late; nothing while reads answer. */
export function Old({ of, what, reads, above = [] }: OldProps) {
  const now = useNow(60_000);
  const reason = why(of);
  if (reason === undefined) return null;
  const at = (answer: Unanswered) => (answer.at === undefined ? undefined : stamp(answer.at, now));
  const time = at(of);
  const line = time === undefined ? undefined : `${what} old: last read at ${time}.`;
  const again = (words: ReactNode) => (
    <OrAgain of={reads && of.error ? of : {}} what={reads}>
      {words}
    </OrAgain>
  );
  const said = above.filter((other) => why(other) === reason);
  if (said.length > 0) {
    if (line === undefined || said.some((other) => at(other) === time)) return null;
    return again(<p className="text-sm text-muted-foreground">{line}</p>);
  }
  return again(
    <Notice tone={of.error === undefined ? "note" : "error"}>
      <p>
        <Words text={reason} />
      </p>
      {line ? <p>{line}</p> : null}
    </Notice>,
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

/** Whether a failed read can be made again by hand, and is being made. */
export interface Again {
  /** Makes the read again. None while nothing failed, or where that cannot mend it. */
  readonly again?: (() => void) | undefined;
  /** Whether a read is on its way, this button's or the page's own. */
  readonly reading?: boolean | undefined;
}

export function againOf({ error, loading, reload }: Read<unknown>): Again {
  return { again: error && mends(error) ? reload : undefined, reading: loading };
}

interface OrAgainProps {
  of: Again;
  /** What the button reads, for its name: "the domains". */
  what: string | undefined;
  /** What is said of the failure. */
  children: ReactNode;
}

/** `children`, and the button beside them: not in the notice, so a screen reader is not read that again as the words of
 * the button change. */
export function OrAgain({ of: { again, reading = false }, what, children }: OrAgainProps) {
  if (!again) return children;
  const words = reading ? "Trying again…" : "Try again";
  return (
    <div className="flex flex-wrap items-center gap-3">
      <div className="min-w-0 flex-1 basis-60">{children}</div>
      {/* As wide with either words, so that nothing moves as it is pressed. */}
      <Button
        size="sm"
        className="min-w-30"
        onClick={again}
        disabled={reading}
        focusableWhenDisabled
        aria-busy={reading}
        aria-label={`${words} to read ${what}`}
      >
        {words}
      </Button>
    </div>
  );
}

/** A page's or a tab's own read that failed, where its content would stand; nothing while it did not. */
export function NotRead({ read, what }: { read: Read<unknown>; what: string }) {
  if (!read.error) return null;
  return (
    <OrAgain of={againOf(read)} what={what}>
      <Notice tone="error">{read.error.message}</Notice>
    </OrAgain>
  );
}
