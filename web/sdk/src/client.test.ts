import assert from "node:assert/strict";
import { test } from "node:test";

import { ApiError, GET_TRIES, call, onCallSuccess, request } from "./client.ts";

const noSleep = async () => undefined;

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

test("a gateway's answer, which says nothing, is told in words with its status", async () => {
  // Over HTTP/2 there is no status text, so while the control plane restarts all a page has is the number.
  globalThis.fetch = (async () => new Response(null, { status: 502 })) as typeof fetch;
  const says = { status: 502, message: "the control plane did not answer (502): try again in a moment" };
  await assert.rejects(call("servers.list", {}, { sleep: noSleep }), says);
  await assert.rejects(call("projects.delete", { name: "shop" }), says);
});

test("a refusal with no reason in it says so, with its status", async () => {
  for (const body of [null, "<h1>Too large</h1>", "{}", '{"message":""}']) {
    globalThis.fetch = (async () => new Response(body, { status: 413 })) as typeof fetch;
    await assert.rejects(call("projects.list", {}), { status: 413, message: "refused with 413, and no reason given" });
  }
});

/** An answer whose head came, and whose body stopped coming halfway. */
function brokenOff(): Response {
  const body = new ReadableStream({
    start(controller) {
      controller.enqueue(new TextEncoder().encode('[{"name":'));
      controller.error(new TypeError("network error"));
    },
  });
  return new Response(body, { status: 200 });
}

test("a call nothing usable came back for says which it was: none, one that broke off, or one it cannot read", async () => {
  const cases: [string, () => Response, string][] = [
    [
      "unreachable",
      () => {
        throw new TypeError("Failed to fetch");
      },
      "the control plane could not be reached: check your connection and try again",
    ],
    ["broken_off", brokenOff, "the control plane's answer (200) broke off: check your connection and try again"],
    [
      "unreadable",
      () => new Response("<h1>Sign in to this Wi-Fi</h1>", { status: 200 }),
      "the control plane's answer (200) could not be read: try again in a moment",
    ],
  ];
  for (const [code, answers, message] of cases) {
    globalThis.fetch = (async () => answers()) as typeof fetch;
    const says = { name: "ApiError", status: 0, code, message };
    await assert.rejects(call("projects.list", {}, { sleep: noSleep }), says);
    await assert.rejects(call("projects.rollback", { name: "shop" }), says);
  }
});

test("a call its caller cuts short throws what fetch does, and blames no connection", async () => {
  const cut = new AbortController();
  globalThis.fetch = ((_url: string, init: RequestInit) =>
    new Promise((_, reject) => {
      init.signal?.addEventListener("abort", () => reject(init.signal?.reason as Error));
    })) as typeof fetch;
  const asked = call("projects.list", {}, { sleep: noSleep, signal: cut.signal });
  cut.abort();
  await assert.rejects(asked, { name: "AbortError" });
});

test("a GET that answers 503 once then 200 is tried again and succeeds", async () => {
  let hits = 0;
  globalThis.fetch = (async () => {
    hits += 1;
    if (hits === 1) return new Response("gateway", { status: 503, statusText: "Unavailable" });
    return new Response(JSON.stringify({ login: "octocat" }), { status: 200 });
  }) as typeof fetch;
  const me = await call("auth.whoami", {}, { sleep: noSleep });
  assert.equal(hits, 2);
  assert.deepEqual(me, { login: "octocat" });
});

test("a GET that answers 503 every time is tried a bounded number of times then refused", async () => {
  let hits = 0;
  globalThis.fetch = (async () => {
    hits += 1;
    return new Response(JSON.stringify({ code: "unavailable", message: "restarting" }), { status: 503 });
  }) as typeof fetch;
  await assert.rejects(call("auth.whoami", {}, { sleep: noSleep }), (error: unknown) => {
    assert.ok(error instanceof ApiError);
    assert.equal(error.status, 503);
    return true;
  });
  assert.equal(hits, GET_TRIES);
});

test("a GET network failure then a 200 recovers without the caller seeing the failure", async () => {
  let hits = 0;
  globalThis.fetch = (async () => {
    hits += 1;
    if (hits === 1) throw new TypeError("Failed to fetch");
    return new Response(JSON.stringify([]), { status: 200 });
  }) as typeof fetch;
  assert.deepEqual(await call("projects.list", {}, { sleep: noSleep }), []);
  assert.equal(hits, 2);
});

test("a POST that answers 503 is not tried again", async () => {
  let hits = 0;
  globalThis.fetch = (async () => {
    hits += 1;
    return new Response(JSON.stringify({ code: "unavailable", message: "restarting" }), { status: 503 });
  }) as typeof fetch;
  await assert.rejects(
    call("projects.create", { name: "shop", repo: "acme/shop" }, { sleep: noSleep }),
    (error: unknown) => {
      assert.ok(error instanceof ApiError);
      assert.equal(error.status, 503);
      return true;
    },
  );
  assert.equal(hits, 1);
});

test("a DELETE that answers 502 is not tried again", async () => {
  let hits = 0;
  globalThis.fetch = (async () => {
    hits += 1;
    return new Response("bad gateway", { status: 502 });
  }) as typeof fetch;
  await assert.rejects(call("projects.delete", { name: "shop" }, { sleep: noSleep }), (error: unknown) => {
    assert.ok(error instanceof ApiError);
    assert.equal(error.status, 502);
    return true;
  });
  assert.equal(hits, 1);
});

test("a PUT that answers 503 is not tried again", async () => {
  let hits = 0;
  globalThis.fetch = (async () => {
    hits += 1;
    return new Response(JSON.stringify({ code: "unavailable", message: "restarting" }), { status: 503 });
  }) as typeof fetch;
  await assert.rejects(
    call("env.set", { name: "shop", key: "X", value: "1" }, { sleep: noSleep }),
    (error: unknown) => {
      assert.ok(error instanceof ApiError);
      assert.equal(error.status, 503);
      return true;
    },
  );
  assert.equal(hits, 1);
});

test("a 404 on a GET is not tried again", async () => {
  let hits = 0;
  globalThis.fetch = (async () => {
    hits += 1;
    return new Response(JSON.stringify({ code: "not_found", message: "gone" }), { status: 404 });
  }) as typeof fetch;
  await assert.rejects(call("projects.get", { name: "shop" }, { sleep: noSleep }), /gone/);
  assert.equal(hits, 1);
});

test("a successful call runs every onCallSuccess listener", async () => {
  let heard = 0;
  const stop = onCallSuccess(() => {
    heard += 1;
  });
  globalThis.fetch = (async () => new Response("[]", { status: 200 })) as typeof fetch;
  await call("projects.list", {});
  assert.equal(heard, 1);
  stop();
  await call("projects.list", {});
  assert.equal(heard, 1);
});
