// What a page draws before anything has answered: an answer this browser kept (decision 0263). Apart from what writes,
// trims and removes (kept-write.ts), which is loaded once the page is drawn, so this part is at most 700 bytes. The
// rules are those of the model `KeptAnswers`: specs/tla/KeptAnswers.md, "What the dashboard has to keep".

import type { Inputs } from "@weft/sdk";

import type { KeptId, KeptOutput } from "./kept-list.ts";

/** The one entry of the storage that holds all that is kept, so that each change to it is one step. */
export const ENTRY = "weft_kept";

/** What is handed in: what of the browser is used, and what the answers' shape is called. */
export interface Browser {
  /** Shared by every tab; missing where the browser refuses it. */
  readonly storage: Storage | undefined;
  /** One lock across tabs; missing in an old browser, which then keeps nothing. */
  readonly locks: { request(name: string, step: () => void): Promise<unknown> } | undefined;
  readonly now: () => number;
  /** The mark of the browser's sign-in (decision 0259), read anew at each call. */
  readonly mark: () => string | undefined;
  /** Names the shape of the answers: what was kept under another is not drawn. */
  readonly shape: string;
}

/** An answer, and when it was asked for. */
export interface KeptAnswer<T> {
  readonly at: number;
  readonly data: T;
}

/** All that is kept. Every answer is of `team`, the newest word on the team, asked at `at`; `null` says there is none. */
export interface Kept {
  readonly mark: string;
  readonly team: string | null;
  readonly at: number;
  readonly shape: string;
  readonly answers: Readonly<Record<string, KeptAnswer<unknown>>>;
}

export function keyOf(id: string, inputs: unknown): string {
  return `${id} ${JSON.stringify(inputs)}`;
}

/** What is kept under `mark`: nothing if it cannot be read, or says it was asked for later than now. The word on the
 * team holds under any shape, the answers only under this one. */
export function keptUnder(mark: string | undefined, { storage, now, shape }: Browser): Kept | undefined {
  try {
    const kept = JSON.parse(storage!.getItem(ENTRY)!) as Kept;
    if (!mark || kept.mark !== mark || !(kept.at <= now())) return undefined;
    return { ...kept, shape, answers: kept.shape === shape ? { ...kept.answers } : {} };
  } catch {
    // Missing, refused or unreadable: as if nothing was kept.
    return undefined;
  }
}

/** The answer kept for a read under the browser's mark of this moment. `told` is the team a tab was told it acts for,
 * `null` for none: it draws no other's. Left out while nothing has answered. */
export function drawKept<Id extends KeptId>(
  id: Id,
  inputs: Inputs[Id],
  browser: Browser,
  told?: string | null,
): KeptAnswer<KeptOutput<Id>> | undefined {
  const kept = keptUnder(browser.mark(), browser);
  if (!kept || (told !== undefined && told !== kept.team)) return undefined;
  return kept.answers[keyOf(id, inputs)] as KeptAnswer<KeptOutput<Id>> | undefined;
}
