// When `useOperation` reads again, and what each reading may share: plain functions, apart from what sends and keeps.

/** How a read may share one already made: never, while it is on its way, then too if its answer is as good as one asked
 * for now (`isCurrent`), or if it was started this recently. */
export type Sharing = "never" | "on-its-way" | "as-first-drawn" | { readonly startedWithinMs: number };

/** How long after a read ends the next is made: always the same, or as the last answer has it (nothing while none has
 * come), which may be not at all. */
export type Wait<T> = number | ((last: T | undefined) => number | undefined);

/** One reading: how it may share another, and how many answers the page is still owed, each `inMs` after the last. */
export interface Round {
  readonly sharing: Sharing;
  readonly owed?: { readonly answers: number; readonly inMs: number } | undefined;
}

/** The reading after `round`, which ended `answered` or refused, and how long until it: `waitMs`, the page's own wait,
 * or sooner while it is owed an answer. Nothing when neither asks for one. */
export function roundAfter(
  { owed }: Round,
  answered: boolean,
  waitMs: number | undefined,
): { readonly round: Round; readonly inMs: number } | undefined {
  const answers = (owed?.answers ?? 0) - (answered ? 1 : 0);
  if (owed && answers > 0) {
    const round = { sharing: "on-its-way", owed: { ...owed, answers } } as const;
    return { round, inMs: Math.min(owed.inMs, waitMs ?? owed.inMs) };
  }
  return waitMs === undefined ? undefined : { round: { sharing: "on-its-way" }, inMs: waitMs };
}

/** How this reading shares: only the first a part makes of something, as it is drawn, takes an answer already in. One
 * repeated would take its own last answer, and one owed after a change is asked for because of it. */
export function sharingOf({ sharing, owed }: Round, first: boolean): Sharing {
  return first && !owed && sharing === "on-its-way" ? "as-first-drawn" : sharing;
}
