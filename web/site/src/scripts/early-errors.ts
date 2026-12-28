// The errors of a page's first moments. PostHog listens for errors by itself, but only once it has started, which waits
// until the page has loaded and the browser is idle (`analytics.ts`). A tool's own script runs before that, so what
// stops it from starting is kept here, in memory alone, and comes again once PostHog listens.

/** How many are kept, so a loop that throws every frame fills no memory. */
export const MOST_KEPT = 10;

const KINDS = ["error", "unhandledrejection"];

/** Keeps the page's uncaught errors and unhandled rejections from now on. What it gives back ends that and has each
 *  come once more: call it in the same step in which something else begins to listen, and none is lost or told twice. */
export function keepErrors(): () => void {
  const kept: Event[] = [];
  const keep = (event: Event) => {
    if (kept.length < MOST_KEPT) kept.push(event);
  };
  for (const kind of KINDS) window.addEventListener(kind, keep);
  return () => {
    for (const kind of KINDS) window.removeEventListener(kind, keep);
    for (const event of kept.splice(0)) window.dispatchEvent(event);
  };
}
