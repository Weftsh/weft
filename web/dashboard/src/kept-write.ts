// Keeps the control plane's answers in the browser, bounds them and removes them (decision 0263). Loaded once the page
// is drawn; what draws them is kept-draw.ts. The rules are those of the model `KeptAnswers`:
// specs/tla/KeptAnswers.md, "What the dashboard has to keep". Whatever the storage or the lock refuses is as if nothing
// was kept: nobody is told.

import { ENTRY, keptUnder, keyOf, type Browser, type Kept, type KeptAnswer } from "./kept-draw.ts";
import { KEPT } from "./kept-list.ts";

/** How many characters are kept at most, the entry's name included: a fifth of what a browser gives a site. */
export const MOST = 1_000_000;

const LOCK = "weft_kept";

/** An answer that came, of any operation: one that is not kept still says which team it was made for. */
export interface Came {
  readonly id: string;
  readonly inputs: unknown;
  /** What it holds; nothing for a refusal, which only says the team. */
  readonly data?: unknown;
  /** The team it names, or `null` where it says that the sign-in is on none. */
  readonly team: string | null;
  /** The mark the tab read before it asked, and when it asked. */
  readonly mark: string | undefined;
  readonly at: number;
}

/** One step across tabs, and whether it was taken. Without a lock nothing is kept, and what may be there from before
 * goes. */
async function alone({ storage, locks }: Browser, step: () => void): Promise<boolean> {
  try {
    if (locks) await locks.request(LOCK, step);
    else storage?.removeItem(ENTRY);
    return locks !== undefined;
  } catch {
    // Refused: nothing is kept.
    return false;
  }
}

/** Removes what is kept under another mark than the browser's, and all of it where there is none: for every page, first
 * of all, and whenever a tab finds another mark (rule 6). */
export function sweepKept(browser: Browser): Promise<boolean> {
  return alone(browser, () => {
    if (!keptUnder(browser.mark(), browser)) browser.storage?.removeItem(ENTRY);
  });
}

/** Keeps the answer that came, if it may be kept, and what it says of the team. */
export function keepAnswer(came: Came, browser: Browser): Promise<boolean> {
  return alone(browser, () => {
    const mark = browser.mark();
    const was = keptUnder(mark, browser);
    let kept = was;
    if (mark && came.mark === mark) {
      if (came.at <= browser.now()) kept = withAnswer(was, came, mark, browser.shape);
      // The clock was put back since it was asked for: whether it is the newer word cannot be told.
      else if (came.team !== was?.team) kept = undefined;
    }
    if (kept) put(kept, browser.storage);
    else browser.storage?.removeItem(ENTRY);
  });
}

/** What is kept once `came` is. The newest word on the team holds (rule 10): another team's answers go with a newer
 * one, and an older answer is kept only if it is of the team the word names. */
function withAnswer(was: Kept | undefined, came: Came, mark: string, shape: string): Kept {
  const newer = !was || came.at > was.at;
  // Two teams named in one moment: neither is the newer, so nothing of either is kept until a later answer.
  const unsure = was?.at === came.at && was.team !== came.team;
  const team = newer ? came.team : unsure ? null : was.team;
  const answers = { ...(team === was?.team ? was.answers : {}) };
  const key = keyOf(came.id, came.inputs);
  const late = (answers[key]?.at ?? 0) > came.at;
  if (team !== null && came.team === team && Object.hasOwn(KEPT, came.id) && came.data && !late) {
    const left = KEPT[came.id as keyof typeof KEPT] as (answer: unknown) => unknown;
    answers[key] = { at: came.at, data: left(came.data) };
  }
  return { mark, team, at: newer ? came.at : was.at, shape, answers };
}

/** Writes it all, or only the word on the team where there is no room, or nothing. */
function put(kept: Kept, storage: Storage | undefined): void {
  try {
    storage?.setItem(ENTRY, bounded(kept));
  } catch {
    // The old text still stands there, perhaps of another team: it goes first.
    storage?.removeItem(ENTRY);
    storage?.setItem(ENTRY, JSON.stringify({ ...kept, answers: {} }));
  }
}

/** Its text, without the oldest answers past `MOST`, and without one that is past it by itself. */
function bounded(kept: Kept): string {
  const text = JSON.stringify(kept);
  if (ENTRY.length + text.length <= MOST) return text;
  const all = MOST - ENTRY.length - JSON.stringify({ ...kept, answers: {} }).length;
  let room = all;
  const answers: Record<string, KeptAnswer<unknown>> = {};
  for (const [key, answer] of Object.entries(kept.answers).sort(([, a], [, b]) => b.at - a.at)) {
    // `"key":{…},`: the braces around it count for the comma, which the last one has not.
    const size = JSON.stringify({ [key]: answer }).length - 1;
    if (size - 1 > all) continue;
    if (size - 1 > room) break;
    answers[key] = answer;
    room -= size;
  }
  return JSON.stringify({ ...kept, answers });
}
