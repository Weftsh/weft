// When a page opened on answers from before says how old they are: once one of them has waited a second for its new one.
// Not for a part opened later on a page that is there, such as a form: the page around it is not as it was then.

import { type Part, partsNow } from "./answered.ts";
import { pageOpenedAt } from "./page-opened.ts";
import { ago } from "./when.ts";

const LATE_MS = 1000;
/** An answer younger than this is as good as new. */
const OLD_MS = 60_000;
/** The parts of a page are drawn within this of its opening, also where the code of a tab is slow to come. */
const OPENING_MS = 10_000;

/** What the page, drawn since `drawnAt`, was opened on and still waits to have anew. */
function waiting(drawnAt: number) {
  const opened = Math.max(drawnAt, pageOpenedAt());
  const old = (part: Part): part is Part & { readonly keptAt: number } =>
    part.keptAt !== undefined && part.begun - opened <= OPENING_MS;
  return partsNow().filter(old);
}

const least = (times: number[]) => (times.length > 0 ? Math.min(...times) : undefined);

/** When the page is to say it, if nothing more is answered by then: nothing while it waits for no answer. */
export function sayAt(drawnAt: number): number | undefined {
  return least(waiting(drawnAt).map(({ keptAt, begun }) => Math.max(begun + LATE_MS, keptAt + OLD_MS)));
}

/** When the oldest answer came that the page still shows from before. */
export function oldestAt(drawnAt: number): number | undefined {
  return least(waiting(drawnAt).map(({ keptAt }) => keptAt));
}

/** The line's words for an answer from `at`: none while it is as good as new. */
export function asItWas(at: number, now: number): string | undefined {
  if (now - at < OLD_MS) return undefined;
  return `Showing this page as it was ${ago(at, now)}. Catching up…`;
}
