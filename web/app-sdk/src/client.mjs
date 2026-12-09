// How this package reaches the control plane (decision 0105): the app's own key, `WEFT_TOKEN`, sent to
// `WEFT_API_URL` for the project `WEFT_PROJECT` (all three are set for every app Weft runs, decision 0057), on the
// routes `routes.mjs` names. Settings are read when a call is made, never on import, so a build that imports this
// package and calls nothing needs none of them.

import { ROUTES } from "./routes.mjs";

/** What the API (or the bucket) answered when it refused: a status, a code such as `forbidden`, and why, in words. */
export class WeftError extends Error {
  /**
   * @param {number} status The HTTP status, or 0 when no request was made.
   * @param {string} code
   * @param {string} message
   */
  constructor(status, code, message) {
    super(message);
    this.name = "WeftError";
    /** @readonly */
    this.status = status;
    /** @readonly */
    this.code = code;
  }
}

/**
 * @typedef {object} Options
 * @property {string} [token] The key: the app's own `WEFT_TOKEN` when left out. A person's or an agent's token works
 *   too, for what it may do.
 * @property {string} [apiUrl] Where the control plane is: `WEFT_API_URL` when left out.
 * @property {string} [project] Which project: `WEFT_PROJECT` when left out.
 * @property {typeof fetch} [fetch] The `fetch` to send requests with: the global one when left out.
 */

/**
 * @typedef {object} Settings
 * @property {string} token
 * @property {string} apiUrl
 * @property {string} project
 * @property {typeof fetch} fetch
 */

/** @type {Array<[keyof Options & string, string]>} */
const NAMES = [
  ["token", "WEFT_TOKEN"],
  ["apiUrl", "WEFT_API_URL"],
  ["project", "WEFT_PROJECT"],
];

/**
 * The settings `options` give, the rest from the environment.
 * @param {Options} options
 * @returns {Settings}
 */
export function settings(options) {
  /** @type {Record<string, string | undefined>} */
  const env = globalThis.process?.env ?? {};
  /** @type {Record<string, string>} */
  const found = {};
  for (const [option, variable] of NAMES) {
    const value = options[option] ?? env[variable];
    if (typeof value !== "string" || value === "") {
      const why = `${variable} is not set: Weft sets it for every app it runs; elsewhere, pass { ${option} }`;
      throw new WeftError(0, "not_configured", why);
    }
    found[option] = value;
  }
  // fetch reads a path segment of `.` or `..` as a step up the path, escaped or not: no project is called either.
  if (found.project === "." || found.project === "..") {
    throw new WeftError(0, "not_configured", `WEFT_PROJECT cannot be "${found.project}": no project is called that`);
  }
  const fetcher = options.fetch ?? globalThis.fetch;
  if (typeof fetcher !== "function") throw new WeftError(0, "not_configured", "no fetch here: pass { fetch }");
  return {
    token: String(found.token),
    apiUrl: String(found.apiUrl).replace(/\/+$/, ""),
    project: String(found.project),
    fetch: fetcher,
  };
}

/** A fresh idempotency key: the global `crypto`'s, or Node's where there is none (Node 18). */
async function freshKey() {
  if (globalThis.crypto?.randomUUID) return globalThis.crypto.randomUUID();
  const { randomUUID } = await import("node:crypto");
  return randomUUID();
}

/**
 * Calls operation `id` of the contract for the project, with `inputs`: in the query string for `GET` and `DELETE`,
 * in a JSON body otherwise. Every write carries an idempotency key, so a request sent twice happens once.
 * @param {Settings} settings
 * @param {keyof typeof ROUTES} id
 * @param {Record<string, unknown>} inputs
 * @param {{ idempotencyKey?: string | undefined }} [options]
 * @returns {Promise<any>}
 */
export async function call(settings, id, inputs, options = {}) {
  const [method, template, ...names] = ROUTES[id];
  const path = template.replace("{name}", encodeURIComponent(settings.project));
  /** @type {Record<string, unknown>} */
  const sent = {};
  for (const spec of names) {
    const name = spec.replace(/\?$/, "");
    if (inputs[name] !== undefined) sent[name] = inputs[name];
  }
  const inQuery = method === "GET" || method === "DELETE";
  const query = new URLSearchParams(Object.entries(sent).map(([name, value]) => [name, String(value)])).toString();
  /** @type {Record<string, string>} */
  const headers = { accept: "application/json", authorization: `Bearer ${settings.token}` };
  /** @type {RequestInit} */
  const init = { method, headers };
  if (!inQuery) {
    headers["content-type"] = "application/json";
    init.body = JSON.stringify(sent);
  }
  if (method !== "GET") headers["idempotency-key"] = options.idempotencyKey ?? (await freshKey());
  const url = `${settings.apiUrl}${path}${inQuery && query ? `?${query}` : ""}`;
  const response = await settings.fetch(url, init);
  const text = await response.text();
  /** @type {any} */
  let answer;
  try {
    answer = text ? JSON.parse(text) : null;
  } catch {
    answer = null;
  }
  if (!response.ok) {
    const code = typeof answer?.code === "string" ? answer.code : "internal";
    const message =
      typeof answer?.message === "string" ? answer.message : response.statusText || `status ${response.status}`;
    throw new WeftError(response.status, code, message);
  }
  return answer;
}

/**
 * Why the bucket refused a request: its status and S3's error code, never its whole answer, which can quote the
 * request it refused.
 * @param {Response} response
 * @param {string} what
 */
export async function bucketRefused(response, what) {
  const text = await response.text().catch(() => "");
  const code = /<Code>([A-Za-z]+)<\/Code>/.exec(text)?.[1];
  return new WeftError(
    response.status,
    "bucket",
    `the bucket refused ${what} (${response.status}${code ? ` ${code}` : ""})`,
  );
}
