import assert from "node:assert/strict";
import { createServer, type RequestListener } from "node:http";
import type { AddressInfo } from "node:net";
import { test } from "node:test";

import { timedCall } from "../scripts/timed-call.mjs";

/** What `timedCall` says of a control plane that does `answer`, given up after `limit` ms. */
async function against(answer: RequestListener, limit: number) {
  const server = createServer(answer);
  await new Promise<void>((listens) => server.listen(0, "127.0.0.1", listens));
  try {
    return await timedCall(`http://127.0.0.1:${(server.address() as AddressInfo).port}/v1/members`, {}, limit);
  } finally {
    server.closeAllConnections();
    server.close();
  }
}

test("times a call to the end of its answer", async () => {
  const { answer, ms } = await against((_, answer) => {
    answer.write("[");
    setTimeout(() => answer.end("]"), 60);
  }, 5000);
  assert.equal(answer?.status, 200);
  assert.ok(ms >= 50, `${ms} ms`);
});

test("gives up on a call that is not answered in time, or not to its end", async () => {
  for (const late of [() => undefined, ((_, answer) => answer.write("[")) satisfies RequestListener]) {
    const { answer, ms } = await against(late, 100);
    assert.equal(answer, undefined);
    assert.ok(ms >= 90, `${ms} ms`);
  }
});

test("fails on a control plane that is gone, which is no time a call took", async () => {
  await assert.rejects(
    against((request) => request.socket.destroy(), 5000),
    /fetch failed/,
  );
  await assert.rejects(
    against((_, answer) => answer.write("[", () => answer.destroy()), 5000),
    /terminated/,
  );
});
