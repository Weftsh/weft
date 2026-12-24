// The dashboard's unhandled errors, reported to error tracking (PostHog's `$exception`) through the control plane
// that serves the page, same origin, so the page's strict policy (decision 0120) allows it. The control plane labels
// them `source: weft-frontend` and `surface: dashboard`. Only the error's type, message, stack and the page's path
// are sent, and a refused call's status and code, which tell one failure from another: never a query string, which can carry a token. When the post cannot leave (a deploy blip, offline), the
// payload waits in memory and is flushed once a later API call succeeds or the browser comes online again.

import { ApiError, onCallSuccess } from "@weft/sdk";

/** Where the control plane takes a browser's error. */
export const CLIENT_ERRORS = "/v1/client-errors";

/** How many errors one page reports, so a loop that throws every frame sends a few, not thousands. */
const MOST_PER_PAGE = 10;

/** How many undelivered reports wait in memory; oldest go first when full. */
export const QUEUE_MAX = 25;

/** How many times one buffered report is posted across flushes before it is dropped. */
const DELIVER_TRIES = 3;

const TYPE_MAX = 200;
const MESSAGE_MAX = 1000;
const STACK_MAX = 8000;
const CODE_MAX = 100;

/** One error as it is posted. */
export interface Report {
  type: string;
  message: string;
  stack: string;
  path: string;
  /** Of an `ApiError` alone: its status, 0 when no answer came. */
  status?: number;
  /** Of an `ApiError` alone: `unavailable`, `internal`, ... */
  code?: string;
}

interface Queued {
  readonly body: Report;
  attempts: number;
}

/** The report for what was thrown, `thrown`, or said, `said`, on the page at `path`. */
export function reportOf(thrown: unknown, said: string, path: string): Report {
  const error = thrown instanceof Error ? thrown : undefined;
  let message = said;
  if (error) message = error.message;
  else if (thrown !== undefined && thrown !== null && !said) message = String(thrown);
  return {
    type: (error?.name ?? (thrown === undefined || thrown === null ? "Error" : typeof thrown)).slice(0, TYPE_MAX),
    message: (message || "error").slice(0, MESSAGE_MAX),
    stack: (error?.stack ?? "").slice(0, STACK_MAX),
    path: path.split(/[?#]/)[0] ?? "",
    // A gateway's own JSON can hold a `code` that is no text, which the control plane would refuse the report for.
    ...(error instanceof ApiError && { status: error.status, code: String(error.code).slice(0, CODE_MAX) }),
  };
}

let sent = 0;
const seen = new Set<string>();
const queue: Queued[] = [];
let flushing = false;
let listening = false;
let stopSuccess: (() => void) | undefined;

/** How many reports wait to be posted once the connection recovers. */
export function bufferedCount(): number {
  return queue.length;
}

/** Drops buffered reports and the per-page caps; for tests only. */
export function resetClientErrorsForTests(): void {
  sent = 0;
  seen.clear();
  queue.length = 0;
  flushing = false;
}

/** Posts one report; never throws, and never calls `report` on its own failure (no loop). */
function post(body: Report): Promise<boolean> {
  return fetch(CLIENT_ERRORS, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
    keepalive: true,
    credentials: "same-origin",
  }).then(
    (response) => response.ok,
    () => false,
  );
}

function enqueue(body: Report): void {
  if (queue.length >= QUEUE_MAX) queue.shift();
  queue.push({ body, attempts: 0 });
}

/** Enqueues a report without posting; for tests of the memory cap. */
export function bufferReportForTests(body: Report): void {
  enqueue(body);
}

/** Tries to post every buffered report; stops on the first still-down answer, drops after `DELIVER_TRIES`. */
export function flushBuffered(): void {
  if (flushing || queue.length === 0) return;
  flushing = true;
  void (async () => {
    try {
      while (queue.length > 0) {
        const item = queue[0];
        if (!item) break;
        const ok = await post(item.body);
        if (ok) {
          queue.shift();
          continue;
        }
        item.attempts += 1;
        if (item.attempts >= DELIVER_TRIES) {
          queue.shift();
          continue;
        }
        break;
      }
    } finally {
      flushing = false;
    }
  })();
}

/** Posts one error; the same error on the same page is posted once. Never throws. */
export function report(thrown: unknown, said = ""): void {
  try {
    if (sent >= MOST_PER_PAGE) return;
    const body = reportOf(thrown, said, typeof location !== "undefined" ? location.pathname : "/");
    const key = `${body.type}\n${body.message}\n${body.path}`;
    if (seen.has(key)) return;
    seen.add(key);
    sent += 1;
    void post(body).then((ok) => {
      if (!ok) enqueue(body);
    });
  } catch {
    // Reporting an error never causes one.
  }
}

/** Listens for uncaught errors and unhandled promise rejections, once per page. */
export function listenForErrors(): void {
  if (listening || typeof window === "undefined") return;
  listening = true;
  window.addEventListener("error", (event: ErrorEvent) => report(event.error ?? undefined, event.message));
  window.addEventListener("unhandledrejection", (event: PromiseRejectionEvent) =>
    report(event.reason ?? "unhandled rejection"),
  );
  window.addEventListener("online", () => flushBuffered());
  stopSuccess = onCallSuccess(() => flushBuffered());
}

/** Stops the success listener; for tests that tear the page down. */
export function stopListeningForTests(): void {
  stopSuccess?.();
  stopSuccess = undefined;
  listening = false;
}
