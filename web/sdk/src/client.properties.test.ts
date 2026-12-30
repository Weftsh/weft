// Properties of the request an operation makes (fast-check, decision 0164): over every route a page may call and
// any text a person could type into it, what reaches the API is what was asked, read as a browser reads the URL.

import assert from "node:assert/strict";
import { test } from "node:test";

import fc from "fast-check";

import { ApiError, call, request } from "./client.ts";
import { ROUTES, type Inputs, type SessionOperationId } from "./operations.ts";

const IDS = Object.keys(ROUTES) as SessionOperationId[];
const BASE = "https://cp.example";
const PLACEHOLDER = /^\{(\w+)\}$/;

/** What a person could type: any text, with the shapes that end a path segment or a URL near the front. */
const typed = fc.oneof(
  fc.string({ unit: "grapheme" }),
  fc.constantFrom("/", "?", "#", "%", "%2e", "%2F", "&x=1", "a/../b", " ", "+", "\u0000", "é", "😀"),
  fc.string({ unit: fc.constantFrom("/", ".", "?", "#", "%", "a", "&", "=") }),
);

/** An operation, and a value for each of its inputs: every one it needs, and any of those it may take. */
const asked = fc.constantFrom(...IDS).chain((id) => {
  const [, template = "", ...rest] = ROUTES[id].split(" ");
  const inPath = template.split("/").flatMap((part) => PLACEHOLDER.exec(part)?.[1] ?? []);
  const required = Object.fromEntries(inPath.map((name) => [name, typed]));
  const optional: Record<string, fc.Arbitrary<string>> = {};
  for (const spec of rest) {
    if (spec.endsWith("?")) optional[spec.slice(0, -1)] = typed;
    else required[spec] = typed;
  }
  return fc
    .record({ ...required, ...optional }, { requiredKeys: Object.keys(required) })
    .map((inputs) => ({ id, template, inPath, inputs: inputs as Record<string, string> }));
});

/** What a browser takes as a step up the path, not a name: `encodeURIComponent` leaves both as they are. */
const isStep = (value: string) => value === "." || value === "..";

test("puts each input in its own path segment, as a browser reads the URL, or refuses to send it", () => {
  fc.assert(
    fc.property(asked, ({ id, template, inPath, inputs }) => {
      const steps = inPath.filter((name) => isStep(inputs[name] ?? ""));
      if (steps.length > 0) {
        assert.throws(
          () => request(id, inputs as Inputs[typeof id], BASE),
          (error: unknown) => error instanceof ApiError && error.code === "invalid_input",
        );
        return;
      }
      const made = request(id, inputs as Inputs[typeof id], BASE);
      const url = new URL(made.url);
      assert.equal(url.origin, BASE);
      assert.equal(url.hash, "");
      const parts = template.split("/");
      const segments = url.pathname.split("/");
      assert.equal(segments.length, parts.length, `${id}: ${made.url}`);
      parts.forEach((part, at) => {
        const name = PLACEHOLDER.exec(part)?.[1];
        assert.equal(decodeURIComponent(segments[at] ?? ""), name ? inputs[name] : part);
      });
    }),
    { numRuns: 2000 },
  );
});

test("sends the inputs the path does not hold, and no others, in the query of a read or the body of a write", () => {
  fc.assert(
    fc.property(asked, ({ id, inPath, inputs }) => {
      fc.pre(inPath.every((name) => !isStep(inputs[name] ?? "")));
      const made = request(id, inputs as Inputs[typeof id], BASE);
      const rest = Object.fromEntries(Object.entries(inputs).filter(([name]) => !inPath.includes(name)));
      const url = new URL(made.url);
      if (made.method === "GET" || made.method === "DELETE") {
        assert.equal(made.body, undefined);
        assert.deepEqual(Object.fromEntries(url.searchParams), rest);
        assert.equal([...url.searchParams.keys()].length, Object.keys(rest).length);
      } else {
        assert.equal(url.search, "");
        assert.deepEqual(JSON.parse(made.body ?? ""), rest);
      }
    }),
    { numRuns: 2000 },
  );
});

/** What a network can do with a call: lose it, answer it with any status and text, or drop the answer halfway. */
const comesBack = fc.oneof(
  fc.string().map((why) => () => Promise.reject(new TypeError(why))),
  fc
    .record({ status: fc.integer({ min: 200, max: 599 }), body: fc.oneof(fc.string(), fc.json()) })
    .map(({ status, body }) => {
      const none = status === 204 || status === 205 || status === 304;
      return () => Promise.resolve(new Response(none ? null : body, { status }));
    }),
  fc.integer({ min: 200, max: 203 }).map((status) => () => {
    const body = new ReadableStream({ start: (controller) => controller.error(new TypeError("network error")) });
    return Promise.resolve(new Response(body, { status }));
  }),
);

test("whatever comes back, a call answers or throws an ApiError that says why in words", async () => {
  const really = globalThis.fetch;
  try {
    await fc.assert(
      fc.asyncProperty(comesBack, fc.constantFrom("projects.list", "projects.rollback"), async (back, id) => {
        globalThis.fetch = back as typeof fetch;
        const inputs = id === "projects.list" ? {} : { name: "shop" };
        await call(id, inputs as Inputs[typeof id], { sleep: async () => undefined }).catch((error: unknown) => {
          assert.ok(error instanceof ApiError, `threw ${String(error)}`);
          assert.notEqual(error.message, "");
        });
      }),
      { numRuns: 500 },
    );
  } finally {
    globalThis.fetch = really;
  }
});
