import assert from "node:assert/strict";
import { test } from "node:test";

import { ApiError, call, request } from "./client.ts";

test("fills the path, and puts the rest in the body of a write", () => {
  const made = request("env.set", { name: "shop", key: "API_URL", value: "https://x", environments: "preview" });
  assert.equal(made.method, "PUT");
  assert.equal(made.url, "/v1/projects/shop/env/API_URL");
  assert.deepEqual(JSON.parse(made.body ?? ""), { value: "https://x", environments: "preview" });
});

test("puts the rest in the query string of a read, and escapes what goes in the path", () => {
  const made = request("logs.get", { name: "a b", after: "7" }, "https://cp.example");
  assert.equal(made.url, "https://cp.example/v1/projects/a%20b/logs?after=7");
  assert.equal(made.body, undefined);
});

test("refuses to send a call that lacks what it needs, in its path or not", () => {
  assert.throws(() => request("projects.create", { name: "shop" } as never), /needs repo/);
  assert.throws(() => request("env.set", { name: "shop", value: "x" } as never), /env.set needs key/);
});

test("refuses a name a browser would read as a step up the path, so a call never reaches another route", () => {
  // `/v1/servers/../remove` is `/v1/remove` once a browser reads it, and `/v1/servers/%2e%2e/remove` too.
  for (const id of [".", ".."]) {
    assert.throws(
      () => request("servers.remove", { id }),
      (error: unknown) => {
        assert.ok(error instanceof ApiError);
        assert.equal(error.code, "invalid_input");
        return true;
      },
    );
  }
  assert.equal(request("servers.remove", { id: "..." }).url, "/v1/servers/.../remove");
});

test("sends an idempotency key with every write, and none with a read", async () => {
  const sent: RequestInit[] = [];
  globalThis.fetch = (async (_url: string, init: RequestInit) => {
    sent.push(init);
    return new Response("[]", { status: 200 });
  }) as typeof fetch;
  await call("projects.list", {});
  await call("projects.rollback", { name: "shop" });
  const keys = sent.map((init) => (init.headers as Record<string, string>)["idempotency-key"]);
  assert.equal(keys[0], undefined);
  assert.match(keys[1] ?? "", /^[0-9a-f-]{36}$/);
  assert.equal(sent[1]?.credentials, "same-origin");
});

test("throws what the API said when it refuses", async () => {
  globalThis.fetch = (async () =>
    new Response(JSON.stringify({ code: "not_found", message: "no project called shop" }), {
      status: 404,
    })) as typeof fetch;
  await assert.rejects(call("projects.get", { name: "shop" }), (error: unknown) => {
    assert.ok(error instanceof ApiError);
    assert.equal(error.code, "not_found");
    assert.equal(error.status, 404);
    assert.equal(error.message, "no project called shop");
    return true;
  });
});
