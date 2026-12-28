import assert from "node:assert/strict";
import { test, type TestContext } from "node:test";
import { answersOf } from "./tool-answers.ts";

type Size = { size: string };

/** A tool asked through a `fetch` made up here: `sent` holds each request, answered when a test says so. */
function made(t: TestContext) {
  const sent: { url: string; init: RequestInit; answer: (response: Response) => void; fail: (why: unknown) => void }[] =
    [];
  t.mock.method(globalThis, "fetch", (url: string, init: RequestInit) => {
    const { promise, resolve, reject } = Promise.withResolvers<Response>();
    sent.push({ url, init, answer: resolve, fail: reject });
    return promise;
  });
  return { sent, tool: answersOf<Size>("vps-size", "Could not reach the sizing API.") };
}

const late = { is: "late" };
const answer = (size: string) => ({ is: "answer", answer: { size } });
const refused = (words: string) => ({ is: "refused", words });

test("asks as the site's own widget", async (t) => {
  const { sent, tool } = made(t);
  const told = tool.ask({ productions: 5 });
  assert.equal(sent[0].url, "/api/tools/vps-size?source=web-widget");
  assert.deepEqual(sent[0].init, {
    method: "POST",
    headers: { "content-type": "application/json", "x-weft-tool-source": "web-widget" },
    body: '{"productions":5}',
  });
  sent[0].answer(Response.json({ size: "small" }));
  assert.deepEqual(await told, answer("small"));
});

test("the newest question's refusal or failure is told in its words", async (t) => {
  const { sent, tool } = made(t);
  const words = async (settle: (request: (typeof sent)[number]) => void) => {
    const told = tool.ask({});
    settle(sent[sent.length - 1]);
    return await told;
  };
  assert.deepEqual(
    await words((r) => r.answer(Response.json({ error: "too many requests" }, { status: 429 }))),
    refused("too many requests"),
  );
  assert.deepEqual(await words((r) => r.answer(Response.json({}, { status: 503 }))), refused("Request failed (503)"));
  assert.deepEqual(await words((r) => r.fail(new TypeError("Failed to fetch"))), refused("Failed to fetch"));
  assert.deepEqual(await words((r) => r.fail("gone")), refused("Could not reach the sizing API."));
});

for (const [how, settle] of [
  ["answered", (r) => r.answer(Response.json({ size: "small" }))],
  ["refused", (r) => r.answer(Response.json({ error: "too many requests" }, { status: 429 }))],
  ["failing", (r) => r.fail(new TypeError("Failed to fetch"))],
] satisfies [string, (request: ReturnType<typeof made>["sent"][number]) => void][]) {
  test(`of two questions, the first ${how} last comes too late`, async (t) => {
    const { sent, tool } = made(t);
    const first = tool.ask({ productions: 5 });
    const second = tool.ask({ productions: 9 });
    sent[1].answer(Response.json({ size: "large" }));
    assert.deepEqual(await second, answer("large"));
    settle(sent[0]);
    assert.deepEqual(await first, late);
  });
}

test("an answer whose body is still being read when the next question is asked comes too late", async (t) => {
  const { sent, tool } = made(t);
  const body = new TransformStream<Uint8Array, Uint8Array>();
  const first = tool.ask({ productions: 5 });
  sent[0].answer(new Response(body.readable));
  const writer = body.writable.getWriter();
  await writer.write(new TextEncoder().encode('{"size":'));
  const second = tool.ask({ productions: 9 });
  await writer.write(new TextEncoder().encode('"small"}'));
  await writer.close();
  assert.deepEqual(await first, late);
  sent[1].answer(Response.json({ size: "large" }));
  assert.deepEqual(await second, answer("large"));
});

test("an answer on its way when the form changes comes too late, before anything is asked again", async (t) => {
  const { sent, tool } = made(t);
  const first = tool.ask({ productions: 5 });
  tool.changed();
  sent[0].answer(Response.json({ size: "small" }));
  assert.deepEqual(await first, late);
  assert.equal(sent.length, 1);
});
