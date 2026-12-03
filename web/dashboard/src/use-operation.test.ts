import assert from "node:assert/strict";
import { test } from "node:test";

import { keptAnswer, preload, read } from "./use-operation.ts";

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
