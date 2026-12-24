// What a server keeps of a project, read from its own router (decisions 0085 and 0099): the API answers a link to each
// server, with a grant for that server's host good for five minutes, and the client reads the link itself. What a
// server keeps goes from its router to whoever asked, never through the control plane.

import { ApiError } from "./client.ts";

/** `RouterLink`: what one server keeps of a project, its whole log (decision 0085) or its full metrics (decision
 * 0099), read from its own router. */
export interface RouterLink {
  readonly server: string;
  /** `https://<host>/.weft/logs?grant=…` or `/.weft/metrics?grant=…`: its grant opens it until `expires_at`, five
   * minutes on. */
  readonly url: string;
  readonly expires_at: number;
}

/** What a router answers at `url`, a link the API signed, as JSON: with no cookie and no referrer, since its grant is
 * all it takes. A refusal is an `ApiError` with the router's status, and an answer that is no JSON one with none; a
 * router out of reach, whatever `fetch` throws. */
export async function readLink<T>(url: string, signal?: AbortSignal): Promise<T> {
  const init: RequestInit = { credentials: "omit", cache: "no-store", referrerPolicy: "no-referrer" };
  if (signal) init.signal = signal;
  const response = await fetch(url, init);
  if (!response.ok) throw new ApiError(response.status, "router", `its router answered ${response.status}`);
  try {
    return (await response.json()) as T;
  } catch (error) {
    if (!(error instanceof SyntaxError)) throw error;
    throw new ApiError(0, "unreadable", "its router's answer could not be read");
  }
}
