import assert from "node:assert/strict";
import { after, before, test } from "node:test";

import { WeftError, weft } from "../src/index.mjs";
import { KEY, standIn } from "./stand-in.mjs";

/** @type {Awaited<ReturnType<typeof standIn>>} */
let api;
/** @type {ReturnType<typeof weft>} */
let shop;

before(async () => {
  api = await standIn();
  shop = weft({ token: KEY, apiUrl: `${api.base}/`, project: "shop" });
});
after(() => api.close());

test("keeps a file by asking for an upload URL with the app's key, then sending the bytes to the bucket alone", async () => {
  await shop.blobs.put("avatars/ada.png", new Uint8Array([1, 2, 3]), { contentType: "image/png" });
  const asked = api.api().at(-1);
  assert.equal(asked?.method, "POST");
  assert.equal(asked?.path, "/v1/projects/shop/blobs");
  assert.deepEqual(JSON.parse(asked?.body ?? ""), { path: "avatars/ada.png" });
  assert.equal(asked?.headers.authorization, `Bearer ${KEY}`);
  assert.match(String(asked?.headers["idempotency-key"]), /^[0-9a-f-]{36}$/);
  const sent = api.bucket().at(-1);
  assert.equal(sent?.method, "PUT");
  assert.equal(sent?.headers["content-type"], "image/png");
  assert.equal(sent?.headers.authorization, undefined, "the Weft key never goes to the bucket");
  assert.deepEqual([...(api.files.get("avatars/ada.png") ?? [])], [1, 2, 3]);
});

test("reads a file back from the bucket, and nothing for a path with no file", async () => {
  await shop.blobs.put("notes/hello.txt", "hello from shop");
  const file = await shop.blobs.get("notes/hello.txt");
  assert.equal(await file?.text(), "hello from shop");
  assert.equal(api.bucket().at(-1)?.headers.authorization, undefined, "the Weft key never goes to the bucket");
  assert.equal(await shop.blobs.get("notes/missing.txt"), null);
});

test("hands out a URL for one file that lasts the seconds asked for", async () => {
  const url = await shop.blobs.url("notes/hello.txt", { expires: 300 });
  assert.ok(url.startsWith(`${api.base}/bucket/`), url);
  const asked = api.api().at(-1);
  assert.equal(asked?.method, "GET");
  assert.equal(asked?.path, "/v1/projects/shop/blobs/url");
  assert.deepEqual(asked?.query, { path: "notes/hello.txt", expires: "300" });
  assert.equal(asked?.headers["idempotency-key"], undefined, "a read needs no idempotency key");
});

test("lists the files under a prefix, with their sizes", async () => {
  await shop.blobs.put("reports/a.csv", "1,2");
  const listed = await shop.blobs.list({ prefix: "reports/" });
  assert.deepEqual(listed.blobs, [{ path: "reports/a.csv", size: 3 }]);
  assert.equal(listed.more, false);
  assert.deepEqual(api.api().at(-1)?.query, { prefix: "reports/" });
  await shop.blobs.list();
  assert.deepEqual(api.api().at(-1)?.query, {}, "no prefix lists every file");
});

test("removes a file, with the idempotency key it is given", async () => {
  await shop.blobs.put("old.txt", "old");
  await shop.blobs.delete("old.txt", { idempotencyKey: "remove-old" });
  const asked = api.api().at(-1);
  assert.equal(asked?.method, "DELETE");
  assert.deepEqual(asked?.query, { path: "old.txt" });
  assert.equal(asked?.headers["idempotency-key"], "remove-old");
  assert.equal(api.files.has("old.txt"), false);
});

test("names the project in the path, encoded", async () => {
  const other = weft({ token: KEY, apiUrl: api.base, project: "a b" });
  await other.blobs.list();
  assert.equal(api.api().at(-1)?.path, "/v1/projects/a%20b/blobs");
});

test("says why the bucket refused, by its code, and never repeats its whole answer", async () => {
  const signedElsewhere = weft({
    token: KEY,
    apiUrl: api.base,
    project: "shop",
    fetch: (url, init) => fetch(String(url).replace(/signed=[^&]*/, "signed=forged"), init),
  });
  await assert.rejects(signedElsewhere.blobs.put("a.txt", "a"), (error) => {
    assert.ok(error instanceof WeftError);
    assert.equal(error.status, 403);
    assert.equal(error.code, "bucket");
    assert.equal(error.message, "the bucket refused the upload of a.txt (403 SignatureDoesNotMatch)");
    return true;
  });
});
