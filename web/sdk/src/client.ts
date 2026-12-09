// Calls an operation of the contract with the browser's session (decision 0042): its inputs fill the path's
// placeholders, and the rest go in the query string (GET, DELETE) or the JSON body (POST, PUT). Every write
// carries an idempotency key, so a request sent twice happens once. Only what a session may be allowed: what only
// the operator's token may do is never sent from a page, so its routes stay off every page.

import { ROUTES, type Inputs, type SessionOperationId } from "./operations.ts";
import type { Outputs } from "./types.ts";

/** What the API answered when it refused: its code (`not_found`, `conflict`, ...) and why, in words. */
export class ApiError extends Error {
  readonly status: number;
  readonly code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.code = code;
  }
}

export interface CallOptions {
  /** Where the API is: this page's own origin when left out, as the dashboard is served by the control plane. */
  readonly base?: string;
  readonly signal?: AbortSignal;
  /** The key a retried write is known by; a fresh one per call when left out. */
  readonly idempotencyKey?: string;
}

type Value = string | boolean;

/** The request an operation and its inputs make: its URL, method and body. */
export function request<Id extends SessionOperationId>(id: Id, inputs: Inputs[Id], base = "") {
  // `ROUTES`, not `OPERATIONS`: a page carries what a request needs, not every operation's summary. A route names
  // only the inputs its path does not hold: each `{name}` in the path is an input, and always given.
  const [method, template, ...names] = ROUTES[id];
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

/** Calls `id` with `inputs`; what it answers, or an `ApiError` saying why not. */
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
  const response = await fetch(url, init);
  const text = await response.text();
  const answer: unknown = text ? JSON.parse(text) : null;
  if (!response.ok) {
    const refusal = (answer ?? {}) as { code?: string; message?: string };
    throw new ApiError(response.status, refusal.code ?? "internal", refusal.message ?? response.statusText);
  }
  return answer as Outputs[Id];
}
