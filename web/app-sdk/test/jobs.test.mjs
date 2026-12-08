import assert from "node:assert/strict";
import { after, before, test } from "node:test";

import { weft } from "../src/index.mjs";
import { KEY, standIn } from "./stand-in.mjs";

/** @type {Awaited<ReturnType<typeof standIn>>} */
let api;
/** @type {ReturnType<typeof weft>} */
let shop;

before(async () => {
  api = await standIn();
  shop = weft({ token: KEY, apiUrl: api.base, project: "shop" });
});
after(() => api.close());

test("queues a job with any JSON payload, its delay, its attempts and its idempotency key", async () => {
  const job = await shop.jobs.enqueue(
    "/api/email",
    { to: "ada" },
    { delay: 60, attempts: 3, idempotencyKey: "order-7" },
  );
  assert.equal(job.id, "bgj_1");
  assert.equal(job.state, "waiting");
  const asked = api.api().at(-1);
  assert.equal(asked?.method, "POST");
  assert.equal(asked?.path, "/v1/projects/shop/jobs");
  assert.deepEqual(JSON.parse(asked?.body ?? ""), {
    path: "/api/email",
    payload: { to: "ada" },
    delay: 60,
    attempts: 3,
  });
  assert.equal(asked?.headers.authorization, `Bearer ${KEY}`);
  assert.equal(asked?.headers["idempotency-key"], "order-7");
});

test("queues a job with no payload, sending only its path", async () => {
  await shop.jobs.enqueue("/api/nightly");
  assert.deepEqual(JSON.parse(api.api().at(-1)?.body ?? ""), { path: "/api/nightly" });
});

test("knows a delivery from Weft by the app's own key, from a Request or Node's headers", () => {
  assert.equal(
    shop.jobs.isFromWeft(new Request("http://app/api/email", { headers: { authorization: `Bearer ${KEY}` } })),
    true,
  );
  assert.equal(shop.jobs.isFromWeft({ headers: { authorization: `Bearer ${KEY}` } }), true);
  assert.equal(shop.jobs.isFromWeft({ headers: { authorization: [`Bearer ${KEY}`] } }), true);
});

test("refuses a request with another key, part of the key, the key with more after it, or none", () => {
  for (const authorization of [
    `Bearer ${KEY.slice(0, -1)}x`,
    `Bearer ${KEY.slice(0, 10)}`,
    `Bearer ${KEY}x`,
    KEY,
    "",
  ]) {
    assert.equal(shop.jobs.isFromWeft({ headers: { authorization } }), false, authorization);
  }
  assert.equal(shop.jobs.isFromWeft({ headers: {} }), false);
  assert.equal(shop.jobs.isFromWeft(new Request("http://app/api/email")), false);
});
