// Background jobs (decision 0057): a request Weft makes to production later, POSTed to a path of the app's own
// with a payload, again until the app answers 2xx. Queued with the app's key; each delivery carries that same key
// as `authorization: Bearer <WEFT_TOKEN>`, which `isFromWeft` checks.

import { call } from "./client.mjs";

/** @typedef {import("./client.mjs").Settings} Settings */

/**
 * How a job's last delivery went.
 * @typedef {object} LastDelivery
 * @property {number} at
 * @property {number} attempt Which attempt it was, from 1.
 * @property {number} [status] The app's answer; absent if it did not answer.
 * @property {string} [why] Why no answer came.
 */

/**
 * A job, as the API answers it: never its payload, which is the app's data.
 * @typedef {object} Job
 * @property {string} id
 * @property {string} path Where in production it is POSTed: `/api/email`.
 * @property {"waiting" | "delivering" | "done" | "dead"} state
 * @property {number} size The payload's size, in bytes.
 * @property {number} attempts How many deliveries it has had.
 * @property {number} max_attempts How many it may have at most.
 * @property {number} created_at
 * @property {number} [due] When it is next due while it waits.
 * @property {number} [settled_at] When it was done, or died.
 * @property {LastDelivery} [last]
 */

/**
 * @typedef {object} EnqueueOptions
 * @property {number} [delay] Seconds before the first delivery, at most 30 days.
 * @property {number} [attempts] How many deliveries at most, 1 to 10: 5 when left out.
 * @property {string} [idempotencyKey] Makes a retried enqueue one job: an order's id, say.
 */

/**
 * A request's headers, from the web's `Request` or `Headers`, or Node's `IncomingMessage`.
 * @typedef {{ headers: { get(name: string): string | null } | Record<string, string | string[] | undefined> }} Incoming
 */

/**
 * `a` and `b` are the same text, compared to the end however early they differ, so how long a refusal takes says
 * nothing about how much of a forged key was right.
 * @param {string} a
 * @param {string} b
 */
function same(a, b) {
  const [x, y] = [new TextEncoder().encode(a), new TextEncoder().encode(b)];
  let differs = x.length ^ y.length;
  for (let i = 0; i < Math.max(x.length, y.length); i += 1) differs |= (x[i] ?? 0) ^ (y[i] ?? 0);
  return differs === 0;
}

/**
 * The job operations, with `settings` read at each call.
 * @param {() => Settings} settings
 */
export function jobsWith(settings) {
  return {
    /**
     * Queues a POST of `payload` to `path` on production: text is sent as it is, any other value as its JSON.
     * @param {string} path
     * @param {unknown} [payload]
     * @param {EnqueueOptions} [options]
     * @returns {Promise<Job>}
     */
    async enqueue(path, payload, options = {}) {
      const inputs = { path, payload, delay: options.delay, attempts: options.attempts };
      return call(settings(), "jobs.enqueue", inputs, options);
    },

    /**
     * Whether `request` was sent by Weft: a job's delivery carries the app's own key, which no visitor has. Answer
     * any other request 401 before doing its job.
     * @param {Incoming} request
     * @returns {boolean}
     */
    isFromWeft(request) {
      const { headers } = request;
      const raw =
        "get" in headers && typeof headers.get === "function"
          ? headers.get("authorization")
          : /** @type {Record<string, string | string[] | undefined>} */ (headers).authorization;
      const given = Array.isArray(raw) ? raw[0] : raw;
      return typeof given === "string" && same(given, `Bearer ${settings().token}`);
    },
  };
}
