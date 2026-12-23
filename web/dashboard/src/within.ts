// A limit on how long a read may take. `AbortSignal.any` and `AbortSignal.timeout` would say it shorter, but are newer
// than some of the browsers the dashboard supports (Safari 16.4, Chrome 111), where they are not there at all.

/** How long a page that repeats a read waits before it gives it up: one that never ends never stops the next. */
export const GIVE_UP_MS = 60_000;

/** What `ask` answers, its signal aborted once `ms` have passed or `stop` is, whichever comes first. */
export async function within<T>(ms: number, stop: AbortSignal, ask: (signal: AbortSignal) => Promise<T>): Promise<T> {
  const either = new AbortController();
  const abort = () => either.abort();
  if (stop.aborted) abort();
  stop.addEventListener("abort", abort, { once: true });
  const timer = setTimeout(abort, ms);
  try {
    return await ask(either.signal);
  } finally {
    clearTimeout(timer);
    stop.removeEventListener("abort", abort);
  }
}
