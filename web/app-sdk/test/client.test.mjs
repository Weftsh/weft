import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { WeftError, blobs, jobs, weft } from "../src/index.mjs";
import { ROUTES } from "../src/routes.mjs";
import { KEY, standIn } from "./stand-in.mjs";

test("reads WEFT_TOKEN, WEFT_API_URL and WEFT_PROJECT when called, as every app Weft runs has them", async () => {
  const api = await standIn();
  const saved = { ...process.env };
  try {
    Object.assign(process.env, { WEFT_TOKEN: KEY, WEFT_API_URL: api.base, WEFT_PROJECT: "shop" });
    await blobs.list();
    await jobs.enqueue("/api/email");
    assert.deepEqual(
      api.api().map((r) => [r.method, r.path, r.headers.authorization]),
      [
        ["GET", "/v1/projects/shop/blobs", `Bearer ${KEY}`],
        ["POST", "/v1/projects/shop/jobs", `Bearer ${KEY}`],
      ],
    );
  } finally {
    process.env = saved;
    await api.close();
  }
});

test("says which variable is missing, when a call is made and not on import", async () => {
  const saved = { ...process.env };
  try {
    delete process.env.WEFT_TOKEN;
    Object.assign(process.env, { WEFT_API_URL: "http://127.0.0.1:1", WEFT_PROJECT: "shop" });
    await assert.rejects(blobs.list(), (error) => {
      assert.ok(error instanceof WeftError);
      assert.equal(error.code, "not_configured");
      assert.match(error.message, /^WEFT_TOKEN is not set/);
      return true;
    });
  } finally {
    process.env = saved;
  }
});

test("refuses a project fetch would read as a step up the path, before any request is made", async () => {
  // `/v1/projects/../blobs` is `/v1/blobs` once fetch reads it, escaped or not.
  for (const project of [".", ".."]) {
    let asked = 0;
    const fetch = /** @type {typeof globalThis.fetch} */ (async () => (asked++, new Response("{}")));
    await assert.rejects(weft({ token: KEY, apiUrl: "http://127.0.0.1:1", project, fetch }).blobs.list(), (error) => {
      assert.ok(error instanceof WeftError);
      assert.equal(error.code, "not_configured");
      return true;
    });
    assert.equal(asked, 0);
  }
});

test("throws the API's refusal with its status, code and words, never the key", async () => {
  const refusal = { status: 403, code: "forbidden", message: "a preview's key cannot keep production's files" };
  const api = await standIn({ refuse: refusal });
  try {
    await assert.rejects(weft({ token: KEY, apiUrl: api.base, project: "shop" }).blobs.list(), (error) => {
      assert.ok(error instanceof WeftError);
      assert.deepEqual([error.status, error.code, error.message], [403, "forbidden", refusal.message]);
      assert.ok(!String(error.stack).includes(KEY));
      return true;
    });
  } finally {
    await api.close();
  }
});

test("calls only routes the contract has, with the inputs it names", () => {
  // `web/sdk/src/operations.ts` is generated from `weft_contracts::OPERATIONS`, and a test of the contract holds it so.
  const generated = readFileSync(new URL("../../sdk/src/operations.ts", import.meta.url), "utf8");
  for (const [id, route] of Object.entries(ROUTES)) {
    const line = generated.split("\n").find((l) => l.trimStart().startsWith(`"${id}": ["`));
    assert.ok(line, `the contract has no route for ${id}`);
    const listed = JSON.parse(line.slice(line.indexOf("["), line.lastIndexOf("]") + 1));
    assert.deepEqual(route, listed, id);
  }
});
