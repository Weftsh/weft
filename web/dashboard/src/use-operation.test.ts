import assert from "node:assert/strict";
import { test } from "node:test";

import { call } from "@weft/sdk";

import { pageOpened } from "./page-opened.ts";
import { type Round, roundAfter, sharingOf } from "./rounds.ts";
import { keptAnswer, preload, read, readWithTime, waitedSince } from "./use-operation.ts";

// A browser with the mark of its sign-in: without one, nothing kept is drawn (use-operation-teams.test.ts).
Object.assign(globalThis, { document: { cookie: "weft_mark=m1" }, location: { protocol: "http:" } });

/** A control plane whose answers the test gives, one request at a time, in the order they were sent. */
function controlPlane() {
  const waiting: { url: string; answer: (body: unknown, status?: number) => void; lose: () => void }[] = [];
  globalThis.fetch = ((url: string) =>
    new Promise<Response>((resolve, reject) => {
      const answer = (body: unknown, status = 200) => resolve(new Response(JSON.stringify(body), { status }));
      waiting.push({ url, answer, lose: () => reject(new TypeError("lost")) });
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

test("a read is waited for since the oldest one nothing has answered since, and no more once one answers", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: Date.now() });
  const sent = controlPlane();
  const inputs = { name: "waited-for" };
  assert.equal(waitedSince("projects.get", inputs), undefined, "nothing was asked");
  const before = Date.now();
  const first = read("projects.get", inputs, "on-its-way");
  const since = waitedSince("projects.get", inputs);
  assert.ok(since !== undefined && since >= before);
  t.mock.timers.tick(5);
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
  await assert.rejects(readWithTime("projects.get", inputs, "on-its-way", 5), /cut short/);
  await preloaded;
  await settle();
  assert.equal(sent, 1);
  assert.equal(waitedSince("projects.get", inputs), undefined);
  await assert.rejects(readWithTime("projects.get", inputs, "on-its-way", 5), /cut short/);
  assert.equal(sent, 2);
});

/** A control plane that never answers: a read of it ends only as it is cut short. Says how many were sent. */
function silent() {
  const sent = { count: 0 };
  globalThis.fetch = ((_url: string, { signal }: RequestInit) => {
    sent.count += 1;
    return new Promise((_, reject) => signal?.addEventListener("abort", () => reject(new Error("cut short"))));
  }) as typeof fetch;
  return sent;
}

test("a read cut short as its part goes is shared by nobody who asks after that, not even at once", async () => {
  const sent = silent();
  const inputs = { name: "left" };
  preload("projects.get", inputs);
  const part = new AbortController();
  const left = assert.rejects(readWithTime("projects.get", inputs, "as-first-drawn", 5000, part.signal), /cut short/);
  assert.equal(sent.count, 1, "the part shares its preload's read");
  part.abort();
  const back = new AbortController();
  const again = assert.rejects(readWithTime("projects.get", inputs, "as-first-drawn", 5000, back.signal), /cut short/);
  assert.equal(sent.count, 2, "who comes back asks anew");
  await left;
  back.abort();
  await again;
});

test("a part that goes once its read has answered leaves the answer to be taken", async () => {
  const sent = controlPlane();
  pageOpened();
  const part = new AbortController();
  const first = readWithTime("projects.get", { name: "answered" }, "as-first-drawn", 5000, part.signal);
  sent[0]?.answer({ name: "answered" });
  await first;
  await settle();
  part.abort();
  await readWithTime("projects.get", { name: "answered" }, "as-first-drawn");
  assert.equal(sent.length, 1);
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

/** What a part of a page does as it is first drawn. */
const drawn = (name: string) => readWithTime("projects.get", { name }, "as-first-drawn");

/** The page is opened, and its preload asks for the project `name` and has its answer. */
async function openedWith(sent: ReturnType<typeof controlPlane>, name: string) {
  pageOpened();
  preload("projects.get", { name });
  sent.at(-1)?.answer({ name });
  await settle();
}

test("parts of a page that draw one after the other share its answer, also once another answer let the second draw", async () => {
  const sent = controlPlane();
  await openedWith(sent, "parts");
  const first = await drawn("parts");
  const other = read("uptime.get", { name: "parts" }, "as-first-drawn");
  sent[1]?.answer({});
  await other;
  assert.deepEqual(await drawn("parts"), first);
  assert.equal(sent.length, 2, "the project and its uptime, each once");
});

test("an answer already in keeps the time it came, however much later the part that takes it is drawn", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  const sent = controlPlane();
  pageOpened();
  preload("projects.get", { name: "time" });
  t.mock.timers.tick(2000);
  sent[0]?.answer({ name: "time" });
  await settle();
  t.mock.timers.tick(7000);
  assert.deepEqual(await drawn("time"), { data: { name: "time" }, at: 1_002_000 });
});

test("an answer asked for before the page was opened is not taken, unless by a second at most", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 2_000_000 });
  const sent = controlPlane();
  await openedWith(sent, "before");
  t.mock.timers.tick(1000);
  pageOpened();
  await drawn("before");
  assert.equal(sent.length, 1, "a link is pointed at just before it is clicked");
  t.mock.timers.tick(1);
  pageOpened();
  drawn("before").catch(() => undefined);
  assert.equal(sent.length, 2);
});

test("an answer that came more than ten seconds ago is not taken", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 3_000_000 });
  const sent = controlPlane();
  await openedWith(sent, "old");
  t.mock.timers.tick(10_000);
  await drawn("old");
  assert.equal(sent.length, 1);
  t.mock.timers.tick(1);
  drawn("old").catch(() => undefined);
  assert.equal(sent.length, 2);
});

test("a change made since an answer was asked for keeps it from being taken, however the change ended", async () => {
  for (const end of ["answer", "refuse", "lose"] as const) {
    const sent = controlPlane();
    const name = `changed-${end}`;
    await openedWith(sent, name);
    const change = call("projects.rollback", { name }).catch(() => undefined);
    drawn(name).catch(() => undefined);
    assert.equal(sent.length, 3, "the change is still on its way");
    sent[2]?.answer({ name });
    if (end === "lose") sent[1]?.lose();
    else sent[1]?.answer({}, end === "refuse" ? 409 : 200);
    await change;
    await settle();
    drawn(name).catch(() => undefined);
    assert.equal(sent.length, 4, "that read too was asked for before the change had ended");
    sent[3]?.answer({ name });
    await settle();
    await drawn(name);
    assert.equal(sent.length, 4, "asked for after the change, the answer is taken");
  }
});

test("an answer asked for while a change was on its way is not taken, before the change ends or after", async () => {
  const sent = controlPlane();
  const change = call("projects.rollback", { name: "during" });
  await openedWith(sent, "during");
  drawn("during").catch(() => undefined);
  assert.equal(sent.length, 3);
  sent[2]?.answer({ name: "during" });
  sent[0]?.answer({});
  await change;
  await settle();
  drawn("during").catch(() => undefined);
  assert.equal(sent.length, 4);
});

test("a read that was refused is asked for again by the part that needs it, whatever was answered before", async () => {
  const sent = controlPlane();
  await openedWith(sent, "refused");
  read("projects.get", { name: "refused" }, "never").catch(() => undefined);
  sent[1]?.answer({ code: "internal", message: "no" }, 500);
  await settle();
  drawn("refused").catch(() => undefined);
  assert.equal(sent.length, 3);
});

test("without the mark of a sign-in, no answer already in is taken", async (t) => {
  const { cookie } = document;
  t.after(() => Object.assign(document, { cookie }));
  Object.assign(document, { cookie: "" });
  const sent = controlPlane();
  await openedWith(sent, "no-mark");
  drawn("no-mark").catch(() => undefined);
  assert.equal(sent.length, 2);
});

test("only the first read of a part takes an answer already in: one repeated, or owed after a change, is made", async () => {
  assert.equal(sharingOf({ sharing: "on-its-way" }, true), "as-first-drawn");
  assert.equal(sharingOf({ sharing: "never" }, true), "never");
  assert.equal(sharingOf({ sharing: "on-its-way", owed: { answers: 1, inMs: 3000 } }, true), "on-its-way");
  const repeated = roundAfter({ sharing: "on-its-way" }, true, 2000);
  assert.ok(repeated);
  assert.equal(sharingOf(repeated.round, false), "on-its-way");
  const sent = controlPlane();
  await openedWith(sent, "repeated");
  read("projects.get", { name: "repeated" }, sharingOf(repeated.round, false)).catch(() => undefined);
  assert.equal(sent.length, 2, "a list read every few seconds never takes its own last answer");
});

test("a refusal waits until it is known who is signed in, and is never told where nobody is", async () => {
  const sent = controlPlane();
  const told: string[] = [];
  const refusedRead = async (name: string) => {
    drawn(name).catch((why: Error) => told.push(why.message));
    sent.at(-1)?.answer({ code: "internal", message: name }, 500);
    await settle();
  };
  await refusedRead("nobody asked who it is");
  assert.deepEqual(told.splice(0), ["nobody asked who it is"]);

  read("auth.whoami", {}, "on-its-way").catch(() => undefined);
  const over = sent.at(-1);
  await refusedRead("the session is over");
  over?.answer({ code: "unauthorized", message: "sign in" }, 401);
  await settle();
  await refusedRead("and known to be");
  assert.deepEqual(told, []);

  const me = read("auth.whoami", {}, "on-its-way");
  const member = sent.at(-1);
  await refusedRead("asked before");
  assert.deepEqual(told, []);
  member?.answer({ login: "octocat" });
  await me;
  await settle();
  assert.deepEqual(told.splice(0), ["asked before"]);
  await refusedRead("asked after");
  assert.deepEqual(told, ["asked after"]);
});
