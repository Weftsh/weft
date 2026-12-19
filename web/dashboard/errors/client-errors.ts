// The dashboard's unhandled errors, reported to error tracking (PostHog's `$exception`) through the control plane
// that serves the page, same origin, so the page's strict policy (decision 0120) allows it. The control plane labels
// them `source: weft-frontend` and `surface: dashboard`. Only the error's type, message, stack and the page's path
// are sent: never a query string, which can carry a token.

/** Where the control plane takes a browser's error. */
export const CLIENT_ERRORS = "/v1/client-errors";

/** How many errors one page reports, so a loop that throws every frame sends a few, not thousands. */
const MOST_PER_PAGE = 10;

const TYPE_MAX = 200;
const MESSAGE_MAX = 1000;
const STACK_MAX = 8000;

/** One error as it is posted. */
export interface Report {
  type: string;
  message: string;
  stack: string;
  path: string;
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
  };
}

let sent = 0;
const seen = new Set<string>();

/** Posts one error; the same error on the same page is posted once. Never throws. */
export function report(thrown: unknown, said = ""): void {
  try {
    if (sent >= MOST_PER_PAGE) return;
    const body = reportOf(thrown, said, location.pathname);
    const key = `${body.type}\n${body.message}\n${body.path}`;
    if (seen.has(key)) return;
    seen.add(key);
    sent += 1;
    void fetch(CLIENT_ERRORS, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
      keepalive: true,
      credentials: "same-origin",
    }).catch(() => undefined);
  } catch {
    // Reporting an error never causes one.
  }
}

let listening = false;

/** Listens for uncaught errors and unhandled promise rejections, once per page. */
export function listenForErrors(): void {
  if (listening || typeof window === "undefined") return;
  listening = true;
  window.addEventListener("error", (event: ErrorEvent) => report(event.error ?? undefined, event.message));
  window.addEventListener("unhandledrejection", (event: PromiseRejectionEvent) =>
    report(event.reason ?? "unhandled rejection"),
  );
}
