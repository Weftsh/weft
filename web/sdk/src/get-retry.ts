// Brief, bounded retries for idempotent GET reads only: a control-plane restart or gateway blip (502/503/504
// or a dropped connection) is tried again with a short backoff, so the dashboard does not flash a connection
// error for a second of downtime. Writes are never retried here; each carries its own idempotency key.

/** Transient gateway answers a GET may recover from. Never 4xx. */
export const TRANSIENT_GET_STATUSES = new Set([502, 503, 504]);

/** How many times a GET is tried, counting the first. */
export const GET_TRIES = 3;

/** Wait before the second and third try (ms): about 1.2 s of backoff over three tries. */
export const GET_BACKOFF_MS = [400, 800] as const;

export type Sleep = (ms: number) => Promise<void>;

/** The real clock between tries; tests pass a no-op so retries stay deterministic. */
export const defaultSleep: Sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Whether this HTTP status may be tried again for `method`. */
export function mayRetryGet(method: string, status: number): boolean {
  return method === "GET" && TRANSIENT_GET_STATUSES.has(status);
}

/** Whether a thrown `fetch` failure is a network blip a GET may try again, not an abort the caller asked for. */
export function isTransientNetworkError(error: unknown, signal?: AbortSignal): boolean {
  if (signal?.aborted) return false;
  if (error instanceof Error && error.name === "AbortError") return false;
  // `fetch` refuses with a TypeError ("Failed to fetch") when nothing answers.
  return true;
}
