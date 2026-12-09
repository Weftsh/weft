// Properties of what this package sends (fast-check, decision 0164): for any project, key and inputs, a call reaches
// the project's own route, as fetch reads the URL, with the key in its header alone and only the inputs its route
// names.

import assert from "node:assert/strict";
import { test } from "node:test";

import fc from "fast-check";

import { WeftError, call, settings } from "../src/client.mjs";
import { ROUTES } from "../src/routes.mjs";

const IDS = /** @type {Array<keyof typeof ROUTES>} */ (Object.keys(ROUTES));

/** Any text, with the shapes that end a path segment or a URL near the front. */
const text = fc.oneof(
  fc.string({ unit: "grapheme" }),
  fc.constantFrom(".", "..", "/", "?", "#", "%", "%2e%2e", "a/../b", " ", "+", "é"),
  fc.string({ unit: fc.constantFrom("/", ".", "?", "#", "%", "a", "&", "=") }),
);

/** A key shaped as the API's are, so that finding it anywhere but its header means it leaked. */
const key = fc.stringMatching(/^wak1\.[A-Za-z0-9_-]{24,48}$/);

/**
 * A fetch that keeps what it was asked and answers `{}`.
 * @returns {{ fetch: typeof fetch, sent: Array<{ url: string, init: RequestInit }> }}
 */
function recording() {
  /** @type {Array<{ url: string, init: RequestInit }>} */
  const sent = [];
  const fetcher = /** @type {typeof fetch} */ (
    async (url, init) => {
      sent.push({ url: String(url), init: init ?? {} });
      return new Response("{}", { status: 200 });
    }
  );
  return { fetch: fetcher, sent };
}

/** What a browser or Node's fetch takes as a step up the path, not a name. */
const isStep = (/** @type {string} */ value) => value === "." || value === "..";

test("reaches the project's own route, as fetch reads the URL, or refuses a project no route can name", async () => {
  await fc.assert(
    fc.asyncProperty(fc.constantFrom(...IDS), text, key, fc.nat(3), async (id, project, token, slashes) => {
      const { fetch, sent } = recording();
      const options = { token, project, apiUrl: `https://cp.example${"/".repeat(slashes)}`, fetch };
      if (project === "" || isStep(project)) {
        assert.throws(
          () => settings(options),
          (error) => error instanceof WeftError && error.status === 0,
        );
        return;
      }
      await call(settings(options), id, {});
      const url = new URL(sent[0]?.url ?? "");
      const [, template] = ROUTES[id];
      const parts = template.split("/");
      const segments = url.pathname.split("/");
      assert.equal(url.origin, "https://cp.example");
      assert.equal(url.hash, "");
      assert.equal(segments.length, parts.length, `${id}: ${url.href}`);
      parts.forEach((part, at) => {
        assert.equal(decodeURIComponent(segments[at] ?? ""), part === "{name}" ? project : part);
      });
    }),
    { numRuns: 1000 },
  );
});

test("sends the key in its header alone, and only the inputs the route names", async () => {
  const anyInputs = fc.dictionary(fc.constantFrom("path", "prefix", "expires", "payload", "token", "other"), text);
  await fc.assert(
    fc.asyncProperty(fc.constantFrom(...IDS), key, anyInputs, async (id, token, inputs) => {
      const { fetch, sent } = recording();
      await call(settings({ token, project: "shop", apiUrl: "https://cp.example", fetch }), id, inputs);
      const { url, init } = sent[0] ?? { url: "", init: {} };
      const headers = /** @type {Record<string, string>} */ (init.headers);
      assert.equal(headers.authorization, `Bearer ${token}`);
      assert.ok(!url.includes(token) && !String(init.body ?? "").includes(token), "the key leaves its header");
      const [method, , ...specs] = ROUTES[id];
      const named = specs.map((spec) => spec.replace(/\?$/, ""));
      const expected = Object.fromEntries(Object.entries(inputs).filter(([name]) => named.includes(name)));
      const got =
        method === "GET" || method === "DELETE"
          ? Object.fromEntries(new URL(url).searchParams)
          : JSON.parse(String(init.body));
      assert.deepEqual(got, expected);
    }),
    { numRuns: 1000 },
  );
});
