import assert from "node:assert/strict";
import { test } from "node:test";

import { keptAnswer, preload, read, type Round, roundAfter, waitedSince } from "./use-operation.ts";

// A browser with the mark of its sign-in: without one, nothing kept is drawn (use-operation-teams.test.ts).
Object.assign(globalThis, { document: { cookie: "weft_mark=m1" }, location: { protocol: "http:" } });

/** A control plane whose answers the test gives, one request at a time, in the order they were sent. */
function controlPlane() {
  const waiting: { url: string; answer: (body: unknown) => void }[] = [];
  globalThis.fetch = ((url: string) =>
    new Promise<Response>((resolve) => {
      waiting.push({ url, answer: (body) => resolve(new Response(JSON.stringify(body), { status: 200 })) });
    })) as typeof fetch;
  return waiting;
}

/** Lets the answers given so far reach whoever waits on them. */
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

test("a page opening shares a read still on its way, and reads again once it has answered", async () => {
  const sent = controlPlane();
  const first = read("projects.get", { name: "on-its-way" }, "on-its-way");
  const second = read("projects.get", { name: "on-its-way" }, "on-its-way");
  assert.equal(sent.length, 1, "one request for both");
  sent[0]?.answer({ name: "on-its-way", revision: 1 });
  assert.deepEqual(await first, await second);
  await settle();
  read("projects.get", { name: "on-its-way" }, "on-its-way").catch(() => undefined);
  assert.equal(sent.length, 2, "an answer already in is never what a page that opens later draws as current");
});

test("keeps the last answer, for a page seen before to draw at once", async () => {
  const sent = controlPlane();
  assert.equal(keptAnswer("projects.get", { name: "kept" }), undefined);
  const answered = read("projects.get", { name: "kept" }, "on-its-way");
  sent[0]?.answer({ name: "kept" });
  await answered;
  await settle();
  assert.deepEqual(keptAnswer("projects.get", { name: "kept" }), { name: "kept" });
});

test("a preload shares a read started under a second ago, so pointing at a link again reads once", async () => {
  const sent = controlPlane();
  preload("projects.get", { name: "pointed-at" });
  sent[0]?.answer({ name: "pointed-at" });
  await settle();
  preload("projects.get", { name: "pointed-at" });
  assert.equal(sent.length, 1);
});

test("a reload after a change reads afresh, even with a read on its way", async () => {
  const sent = controlPlane();
  read("projects.get", { name: "changed" }, "on-its-way").catch(() => undefined);
  read("projects.get", { name: "changed" }, "never").catch(() => undefined);
  assert.equal(sent.length, 2);
});

test("an older read answering late never replaces a newer one's answer", async () => {
  const sent = controlPlane();
  const older = read("projects.get", { name: "late" }, "on-its-way");
  const newer = read("projects.get", { name: "late" }, "never");
  sent[1]?.answer({ name: "late", revision: 2 });
  await newer;
  sent[0]?.answer({ name: "late", revision: 1 });
  await older;
  await settle();
  assert.deepEqual(keptAnswer("projects.get", { name: "late" }), { name: "late", revision: 2 });
});

test("a read is waited for since the oldest one nothing has answered since, and no more once one answers", async () => {
  const sent = controlPlane();
  const inputs = { name: "waited-for" };
  assert.equal(waitedSince("projects.get", inputs), undefined, "nothing was asked");
  const before = Date.now();
  const first = read("projects.get", inputs, "on-its-way");
  const since = waitedSince("projects.get", inputs);
  assert.ok(since !== undefined && since >= before);
  await new Promise((resolve) => setTimeout(resolve, 5));
  const second = read("projects.get", inputs, "never");
  assert.equal(waitedSince("projects.get", inputs), since, "asking again does not start the wait again");
  sent[0]?.answer({ name: "waited-for" });
  await first;
  assert.equal(waitedSince("projects.get", inputs), since, "the newer read is still on its way");
  sent[1]?.answer({ name: "waited-for" });
  await second;
  await settle();
  assert.equal(waitedSince("projects.get", inputs), undefined);
});

test("a read that never ends fails once its time is up, for all who share it, and the next is asked for anew", async () => {
  let sent = 0;
  globalThis.fetch = ((_url: string, { signal }: RequestInit) => {
    sent += 1;
    return new Promise((_, reject) => signal?.addEventListener("abort", () => reject(new Error("cut short"))));
  }) as typeof fetch;
  const inputs = { name: "hung" };
  // A preload waits for good; the page that shares its read does not.
  const preloaded = assert.rejects(read("projects.get", inputs, "on-its-way"), /cut short/);
  await assert.rejects(read("projects.get", inputs, "on-its-way", 5), /cut short/);
  await preloaded;
  await settle();
  assert.equal(sent, 1);
  assert.equal(waitedSince("projects.get", inputs), undefined);
  await assert.rejects(read("projects.get", inputs, "on-its-way", 5), /cut short/);
  assert.equal(sent, 2);
});

test("a page reads again after its own wait, answered or refused, and not at all when it gives none", () => {
  const round: Round = { sharing: "never" };
  const next = { round: { sharing: "on-its-way" }, inMs: 2000 };
  assert.deepEqual(roundAfter(round, true, 2000), next);
  assert.deepEqual(roundAfter(round, false, 2000), next);
  assert.equal(roundAfter(round, true, undefined), undefined);
  assert.equal(roundAfter(round, false, undefined), undefined);
});

test("a page owed one more answer after a change asks until it has it, then goes back to its own wait", () => {
  const change: Round = { sharing: "never", owed: { answers: 2, inMs: 3000 } };
  const refused = roundAfter(change, false, undefined);
  assert.deepEqual(refused, { round: { sharing: "on-its-way", owed: { answers: 2, inMs: 3000 } }, inMs: 3000 });
  const more = roundAfter(change, true, 30_000);
  assert.deepEqual(more, { round: { sharing: "on-its-way", owed: { answers: 1, inMs: 3000 } }, inMs: 3000 });
  assert.ok(more);
  assert.deepEqual(roundAfter(more.round, false, undefined), more, "a refusal is no answer");
  assert.equal(roundAfter(more.round, true, undefined), undefined);
  assert.equal(roundAfter(more.round, true, 30_000)?.inMs, 30_000);
  assert.equal(roundAfter(change, true, 2000)?.inMs, 2000, "a shorter wait of the page's own is kept");
});
