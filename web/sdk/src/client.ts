// Calls an operation of the contract with the browser's session (decision 0042): its inputs fill the path's
// placeholders, and the rest go in the query string (GET, DELETE) or the JSON body (POST, PUT). Every write
// carries an idempotency key, so a request sent twice happens once. Only what a session may be allowed: what only
// the operator's token may do is never sent from a page, so its routes stay off every page. Idempotent GETs are
// tried again briefly on a transient network failure or 502/503/504 so a deploy blip does not flash an error.

import {
  GET_BACKOFF_MS,
  GET_TRIES,
  TRANSIENT_GET_STATUSES,
  defaultSleep,
  isTransientNetworkError,
  mayRetryGet,
  type Sleep,
} from "./get-retry.ts";
import { type Inputs, type Method, ROUTES, type SessionOperationId } from "./operations.ts";
import type { Outputs } from "./types.ts";

/**
 * What the API answered when it refused: its code (`not_found`, `conflict`, ...) and why, in words. Its status is 0
 * when no answer came that could be used, and its code then says what went wrong (`unanswered`).
 */
export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  /** Whether it says that there is a demo to look around, as `auth.whoami` tells somebody signed out (decision 2439). */
  readonly offersDemo: boolean;

  constructor(status: number, code: string, message: string, offersDemo = false) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.code = code;
    this.offersDemo = offersDemo;
  }
}

/** The header in which an answer names the team it was made for (decision 0259). */
const TEAM_HEADER = "x-weft-team";

/** The header in which a refusal says that there is a demo. */
const DEMO_HEADER = "x-weft-demo";

/** The code of the `ApiError` a call throws when its `Watch` would not have the answer. */
export const DROPPED = "dropped";

/** What came back for a question, refused or not. */
export interface Answer {
  readonly status: number;
  /** The team it was made for, if it names one. */
  readonly team: string | undefined;
  /** What it holds, or nothing when that could not be read. */
  readonly body: unknown;
}

/** Runs as a request is sent, a second try too. What it gives runs as the answer comes, and says whether to use it. */
export type Watch = (id: SessionOperationId, inputs: unknown) => (answer: Answer) => boolean;

let watching: Watch | undefined;

/** Has `watch` see every call that does not bring a `watch` of its own. */
export function watchCalls(watch: Watch | undefined): void {
  watching = watch;
}

/** Runs as a change is sent: any call but a GET. What it gives runs once that has ended, however it did. */
export type ChangeWatch = () => () => void;

let changing: ChangeWatch | undefined;

/** Has `watch` hear of every change. */
export function watchChanges(watch: ChangeWatch | undefined): void {
  changing = watch;
}

export interface CallOptions {
  /** Where the API is: this page's own origin when left out, as the dashboard is served by the control plane. */
  readonly base?: string;
  readonly signal?: AbortSignal;
  /** The key a retried write is known by; a fresh one per call when left out. */
  readonly idempotencyKey?: string;
  /** Wait between GET retries; the real clock when left out. Tests pass a no-op. */
  readonly sleep?: Sleep;
  /** Sees this call, in the place of the one that sees them all. */
  readonly watch?: Watch;
}

type Value = string | boolean;
type SuccessListener = () => void;

const succeeded = new Set<SuccessListener>();

/** Runs `listener` after every successful API call; returns a function that stops it. */
export function onCallSuccess(listener: SuccessListener): () => void {
  succeeded.add(listener);
  return () => {
    succeeded.delete(listener);
  };
}

function tellSuccess(): void {
  for (const listener of succeeded) {
    try {
      listener();
    } catch {
      // A listener must not break the call that recovered.
    }
  }
}

/** The request an operation and its inputs make: its URL, method and body. */
export function request<Id extends SessionOperationId>(id: Id, inputs: Inputs[Id], base = "") {
  // `ROUTES`, not `OPERATIONS`: a page carries what a request needs, not every operation's summary. A route names
  // only the inputs its path does not hold: each `{name}` in the path is an input, and always given.
  const [method, template, ...names] = ROUTES[id].split(" ") as [Method, string, ...string[]];
  const given = inputs as Readonly<Record<string, Value | undefined>>;
  const needs = (name: string) => new ApiError(0, "invalid_input", `${id} needs ${name}`);
  const path = template.replace(/\{(\w+)\}/g, (_, name: string) => {
    const value = given[name];
    if (value === undefined) throw needs(name);
    // A browser reads a segment of `.` or `..` as a step up the path, escaped or not, so `servers.remove` of `..`
    // would go to `/v1/remove`: no name the API gives is either, and none is sent.
    if (value === "." || value === "..") throw new ApiError(0, "invalid_input", `${name} cannot be "${value}"`);
    return encodeURIComponent(String(value));
  });
  const rest: Record<string, Value> = {};
  for (const spec of names) {
    const required = !spec.endsWith("?");
    const name = required ? spec : spec.slice(0, -1);
    const value = given[name];
    if (value !== undefined) rest[name] = value;
    else if (required) throw needs(name);
  }
  const inQuery = method === "GET" || method === "DELETE";
  const query = new URLSearchParams(Object.entries(rest).map(([k, v]) => [k, String(v)])).toString();
  return {
    method,
    url: `${base}${path}${inQuery && query ? `?${query}` : ""}`,
    body: inQuery ? undefined : JSON.stringify(rest),
  };
}

/**
 * What a refused call throws: what the API said, or words with the status when the answer gives no reason. A gateway in
 * front of a control plane that is restarting answers for it with a bare page, and HTTP/2 has no status text to show.
 */
function refusalOf({ status, answer, offersDemo }: Refused): ApiError {
  const refusal = (answer ?? {}) as { code?: string; message?: string };
  const unsaid = TRANSIENT_GET_STATUSES.has(status)
    ? `the control plane did not answer (${status}): try again in a moment`
    : `refused with ${status}, and no reason given`;
  return new ApiError(status, refusal.code ?? "internal", refusal.message || unsaid, offersDemo);
}

function parseBody(text: string): unknown {
  return text ? JSON.parse(text) : null;
}

/** An answer that said it went well, and then could not be used. */
class Unusable extends Error {
  readonly code: "broken_off" | "unreadable";

  constructor(code: "broken_off" | "unreadable", message: string) {
    super(message);
    this.code = code;
  }
}

/** What an answer that went well holds. Its head can come and its body not, and a Wi-Fi's sign-in page is no JSON. */
async function answerOf(response: Response): Promise<unknown> {
  const answer = `the control plane's answer (${response.status})`;
  let text: string;
  try {
    text = await response.text();
  } catch {
    throw new Unusable("broken_off", `${answer} broke off: check your connection and try again`);
  }
  try {
    return parseBody(text);
  } catch {
    throw new Unusable("unreadable", `${answer} could not be read: try again in a moment`);
  }
}

/**
 * What a call throws when nothing usable came back. Each way has its own words, since they are all that a person, and
 * a report of the error, has to tell a lost connection from an answer that was no good. A call its caller cut short
 * throws what `fetch` does: only the caller knows why.
 */
function unanswered(error: unknown, signal: AbortSignal | undefined): unknown {
  if (error instanceof ApiError || signal?.aborted) return error;
  if (error instanceof Unusable) return new ApiError(0, error.code, error.message);
  return new ApiError(0, "unreachable", "the control plane could not be reached: check your connection and try again");
}

interface Refused {
  readonly ok: false;
  readonly status: number;
  readonly answer: unknown;
  readonly offersDemo: boolean;
}

type Once = { readonly ok: true; readonly answer: unknown } | Refused;

async function once(url: string, init: RequestInit, uses: ReturnType<Watch> | undefined): Promise<Once> {
  const response = await fetch(url, init);
  const { ok, status, headers } = response;
  const came = ok ? answerOf(response) : response.text().then(parseBody, () => null);
  const body = await came.catch(() => null);
  // The head names the team, so it is heard when the body broke off, too.
  if (uses && !uses({ status, team: headers.get(TEAM_HEADER) ?? undefined, body })) {
    throw new ApiError(0, DROPPED, "you act for another team, or signed in again, since this was asked");
  }
  return ok ? { ok, answer: await came } : { ok, status, answer: body, offersDemo: headers.has(DEMO_HEADER) };
}

/** One GET try, then the next after backoff when the answer was a transient blip. */
async function getWithRetries(
  ask: () => Promise<Once>,
  sleep: Sleep,
  signal: AbortSignal | undefined,
  attempt: number,
): Promise<unknown> {
  try {
    const result = await ask();
    if (result.ok) return result.answer;
    if (mayRetryGet("GET", result.status) && attempt + 1 < GET_TRIES) {
      await sleep(GET_BACKOFF_MS[attempt] ?? GET_BACKOFF_MS[GET_BACKOFF_MS.length - 1]!);
      return getWithRetries(ask, sleep, signal, attempt + 1);
    }
    throw refusalOf(result);
  } catch (error) {
    if (error instanceof ApiError) throw error;
    if (!isTransientNetworkError(error, signal) || attempt + 1 >= GET_TRIES) throw error;
    await sleep(GET_BACKOFF_MS[attempt] ?? GET_BACKOFF_MS[GET_BACKOFF_MS.length - 1]!);
    return getWithRetries(ask, sleep, signal, attempt + 1);
  }
}

/** Calls `id` with `inputs`; what it answers, or an `ApiError` saying why not, unless `options.signal` cut it short. */
export async function call<Id extends SessionOperationId>(
  id: Id,
  inputs: Inputs[Id],
  options: CallOptions = {},
): Promise<Outputs[Id]> {
  const { method, url, body } = request(id, inputs, options.base);
  const headers: Record<string, string> = { accept: "application/json" };
  if (body !== undefined) headers["content-type"] = "application/json";
  if (method !== "GET") headers["idempotency-key"] = options.idempotencyKey ?? crypto.randomUUID();
  const init: RequestInit = { method, headers, credentials: "same-origin" };
  if (body !== undefined) init.body = body;
  if (options.signal) init.signal = options.signal;
  const sleep = options.sleep ?? defaultSleep;
  const ask = () => once(url, init, (options.watch ?? watching)?.(id, inputs));

  const ended = method === "GET" ? undefined : changing?.();
  let answer: unknown;
  try {
    if (method === "GET") {
      answer = await getWithRetries(ask, sleep, options.signal, 0);
    } else {
      const result = await ask();
      if (!result.ok) throw refusalOf(result);
      answer = result.answer;
    }
  } catch (error) {
    throw unanswered(error, options.signal);
  } finally {
    ended?.();
  }
  tellSuccess();
  return answer as Outputs[Id];
}

export { GET_BACKOFF_MS, GET_TRIES, TRANSIENT_GET_STATUSES } from "./get-retry.ts";
