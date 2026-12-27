// What an open tab does with answers when its session comes to act for another team, for none, or is over: the rules of
// "What the dashboard has to keep" in specs/tla/KeptAnswers.md that are about what a tab shows. `KeptAnswers`
// is their model.

import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";

import { ApiError, call, request } from "@weft/sdk";

import { began, keptAnswer, onBeganAfresh, read } from "./use-operation.ts";

interface Given {
  readonly team?: string;
  readonly status?: number;
}

let sent: { readonly to: string; readonly answer: (body: unknown, given?: Given) => Promise<void> }[] = [];
let marks = 0;

const ME = request("auth.whoami", {}).url;

const signIn = (mark: string | undefined) => {
  Object.assign(globalThis, { document: { cookie: mark ? `weft_mark=${mark}` : "" }, location: { protocol: "http:" } });
};

/** What was asked since `from`, in order. */
const askedSince = (from: number) => sent.slice(from).map(({ to }) => to);
/** Reads as a page does when it opens. */
const list = () => read("projects.list", {}, "on-its-way");
const who = () => read("auth.whoami", {}, "on-its-way");
const dropped = (error: unknown) => error instanceof ApiError && error.code === "dropped";

/** A new sign-in, told of team `a`, whose projects are on the page. */
beforeEach(async () => {
  sent = [];
  globalThis.fetch = ((url: string) =>
    new Promise<Response>((resolve) => {
      const answer = async (body: unknown, { team, status = 200 }: Given = {}) => {
        resolve(new Response(JSON.stringify(body), { status, headers: team ? { "x-weft-team": team } : {} }));
        await new Promise((settled) => setTimeout(settled, 0));
      };
      sent.push({ to: url, answer });
    })) as typeof fetch;
  marks += 1;
  signIn(`m${marks}`);
  const shown = [who(), list()];
  await sent[0]?.answer({ login: "octocat", team: "a" });
  await sent[1]?.answer(["old"], { team: "a" });
  await Promise.all(shown);
  assert.deepEqual(keptAnswer("projects.list", {}), ["old"], "a page seen before shows its last answer at once");
});

test("rule 8: auth.whoami names another team while the list is on its way, and the old list is gone at once", async () => {
  const at = began();
  let told = 0;
  const stop = onBeganAfresh(() => (told += 1));
  const [late, me] = [list(), who()];
  const lost = assert.rejects(late, dropped);
  await sent[3]?.answer({ login: "octocat", team: "b" });
  stop();
  assert.equal(told, 1);
  assert.equal(began(), at + 1);
  assert.equal(keptAnswer("projects.list", {}), undefined);
  assert.equal((await me).team, "b");
  assert.equal(keptAnswer("auth.whoami", {})?.team, "b", "what brought the news is of the new team");
  const fresh = list();
  await sent[2]?.answer(["old"], { team: "a" });
  await lost;
  assert.equal(keptAnswer("projects.list", {}), undefined, "rule 7: the old team's late answer is not kept");
  await sent[4]?.answer(["new"], { team: "b" });
  assert.deepEqual(await fresh, ["new"]);
});

test("rule 8: another operation's answer brings the news, one that changes something too, and who it is is asked again", async () => {
  const at = began();
  const made = call("projects.create", { name: "blog", repo: "acme/blog" });
  await sent[2]?.answer({ name: "blog" }, { team: "b" });
  await made;
  assert.equal(keptAnswer("projects.list", {}), undefined);
  assert.equal(keptAnswer("auth.whoami", {}), undefined, "the header reads it again");
  const listed = list();
  await sent[3]?.answer({ message: "no" }, { team: "c", status: 403 });
  await assert.rejects(listed, /no/);
  assert.equal(began(), at + 2, "a refusal names the team as well");
});

test("whoever reads the same while the news comes in shares the answer that brought it", async () => {
  const old = who();
  let shared: ReturnType<typeof who> | undefined;
  const stop = onBeganAfresh(() => queueMicrotask(() => (shared = who())));
  await sent[2]?.answer({ message: "on no team" }, { status: 403 });
  stop();
  await assert.rejects(old, /on no team/);
  await assert.rejects(shared ?? Promise.resolve(), /on no team/);
  assert.equal(sent.length, 3);
});

test("rule 9: a 403 from auth.whoami drops what is kept, and one from another operation drops nothing", async () => {
  const refused = assert.rejects(read("servers.list", {}, "never"), /may not/);
  await sent[2]?.answer({ message: "may not" }, { status: 403 });
  await refused;
  assert.deepEqual(keptAnswer("projects.list", {}), ["old"]);
  const none = assert.rejects(who(), /on no team/);
  await sent[3]?.answer({ message: "on no team" }, { status: 403 });
  await none;
  assert.equal(keptAnswer("projects.list", {}), undefined);
});

test("a 401 from another operation asks auth.whoami again, whose answer decides", async () => {
  const over = () => assert.rejects(call("env.unset", { name: "shop", key: "X" }), /sign in/);
  let refused = over();
  await sent[2]?.answer({ message: "sign in" }, { status: 401 });
  await refused;
  assert.deepEqual(askedSince(3), [ME]);
  await sent[3]?.answer({ login: "octocat", team: "a" });
  assert.deepEqual(keptAnswer("projects.list", {}), ["old"], "still signed in: nothing goes");
  refused = over();
  await sent[4]?.answer({ message: "sign in" }, { status: 401 });
  await refused;
  await sent[5]?.answer({ message: "sign in" }, { status: 401 });
  assert.equal(keptAnswer("projects.list", {}), undefined);
  assert.equal(sent.length, 6);
});

test("a 401 while auth.whoami is on its way has it asked once more, as that may be from before", async () => {
  const me = who();
  const refused = [call("jobs.list", { name: "shop" }), call("env.list", { name: "shop" })].map((one) =>
    assert.rejects(one, /sign in/),
  );
  await sent[3]?.answer({ message: "sign in" }, { status: 401 });
  await sent[4]?.answer({ message: "sign in" }, { status: 401 });
  await Promise.all(refused);
  assert.equal(sent.length, 5);
  await sent[2]?.answer({ login: "octocat", team: "a" });
  await me;
  assert.deepEqual(askedSince(5), [ME], "once for both");
  await sent[5]?.answer({ login: "octocat", team: "a" });
  assert.equal(sent.length, 6);
});

test("rules 2 and 5: an answer asked for under another mark is dropped, and the tab begins afresh", async () => {
  const at = began();
  const late = assert.rejects(list(), dropped);
  signIn("another");
  assert.equal(keptAnswer("projects.list", {}), undefined, "rule 4: not drawn from the moment the mark is another");
  await sent[2]?.answer(["old"], { team: "a" });
  await late;
  assert.equal(began(), at + 1);
  assert.equal(sent.length, 3, "the page's parts begin anew, and read for themselves");
});

test("rules 2 and 4: with no mark then and none now an answer is shown, and nothing kept is drawn", async () => {
  signIn(undefined);
  const shown = list();
  await sent[2]?.answer(["shown"], { team: "a" });
  assert.deepEqual(await shown, ["shown"]);
  assert.equal(keptAnswer("projects.list", {}), undefined);
});

test("rule 7: an answer dropped while the page stays as it is is asked for again", async () => {
  signIn("first-visit");
  const [me, listed] = [who(), list()];
  await sent[3]?.answer(["new"], { team: "b" });
  assert.deepEqual(await listed, ["new"]);
  const at = began();
  await sent[2]?.answer({ login: "octocat", team: "a" });
  assert.equal(began(), at, "it takes nothing down");
  assert.deepEqual(askedSince(4), [ME]);
  await sent[4]?.answer({ login: "octocat", team: "b" });
  assert.equal((await me).team, "b");
});
