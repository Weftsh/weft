// Holds that the parts are joined as "What the dashboard has to keep" in specs/tla/KeptAnswers.md says: the browser's
// storage, lock and mark, what a page asks and is answered, and what a page just loaded draws. A visit is the modules
// loaded anew, as a page has them.

import assert from "node:assert/strict";
import { register } from "node:module";
import { beforeEach, test } from "node:test";

import { call, request } from "@weft/sdk";

import { ENTRY } from "./kept-draw.ts";

// What writes is loaded only when it is first asked for, and always late here: a test that does not wait for it fails.
const late = `export async function load(url, context, next) {
  if (url.endsWith("/kept-write.ts")) await new Promise((done) => setTimeout(done, 50));
  return next(url, context);
}`;
register(`data:text/javascript,${encodeURIComponent(late)}`);

const ME = request("auth.whoami", {}).url;
const PROJECTS = request("projects.list", {}).url;

const entries = new Map<string, string>();
const kept = () => JSON.parse(entries.get(ENTRY) ?? "null") as { team: string; answers: object; mark: string } | null;
const signIn = (mark?: string) => {
  Object.assign(globalThis, { document: { cookie: mark ? `weft_mark=${mark}` : "" }, location: { protocol: "http:" } });
};
let answers: Record<string, () => Response> = {};
const says =
  (body: unknown, team?: string, status = 200) =>
  () =>
    new Response(JSON.stringify(body), { status, headers: team ? { "x-weft-team": team } : {} });
/** Lets what `keep()` began end: it writes once `kept-write.ts` is loaded, and the same module is waited for here. */
const settled = async () => {
  await import("./kept-write.ts");
  await new Promise((done) => setImmediate(done));
};

/** What the browser does with the frame a page asks for: draws it at once, but where a test holds it. */
let draws: (frame: () => void) => void;

Object.assign(globalThis, {
  requestAnimationFrame: (frame: () => void) => draws(frame),
  window: {
    localStorage: {
      getItem: (key: string) => entries.get(key) ?? null,
      setItem: (key: string, text: string) => entries.set(key, text),
      removeItem: (key: string) => entries.delete(key),
    },
  },
});
Object.defineProperty(globalThis, "navigator", {
  configurable: true,
  value: { locks: { request: async (_name: string, step: () => void) => step() } },
});
globalThis.fetch = (async (url: string) => {
  const answer = answers[url];
  return answer ? answer() : new Promise(() => undefined);
}) as typeof fetch;

let visits = 0;
/** A page just loaded: what it draws before any answer, and what it asks with. */
async function visit() {
  visits += 1;
  const page = (await import(`./use-operation.ts?visit=${visits}`)) as typeof import("./use-operation.ts");
  let login: string | undefined;
  assert.equal(page.keptAnswer("auth.whoami", {}), undefined, "the first draw is the one in the page's file");
  page.drawWhoBefore((me) => (login = me.login));
  const projects = () => page.keptAnswer("projects.list", {});
  const ask = async (...ids: ("auth.whoami" | "projects.list")[]) => {
    // The reads themselves are waited for: one is sent only once what was kept is painted, late on a busy machine.
    await Promise.all(ids.map((id) => page.read(id, {}, "never").catch(() => undefined)));
    await settled();
  };
  return { page, login, projects, ask };
}

beforeEach(async () => {
  draws = (frame) => setTimeout(frame);
  entries.clear();
  signIn("m1");
  answers = {
    [ME]: says({ login: "octocat", operator: false, team: "a" }, "a"),
    [PROJECTS]: says([{ name: "shop" }], "a"),
  };
  await (await visit()).ask("auth.whoami", "projects.list");
  answers = {};
});

test("a page just loaded draws what an earlier visit was answered, under the mark and the team it was made for", async () => {
  assert.deepEqual([kept()?.team, kept()?.mark], ["a", "m1"]);
  const { login, projects } = await visit();
  assert.equal(login, "octocat");
  assert.deepEqual(projects(), [{ name: "shop" }]);
});

test("a page that draws what was kept sends its reads once that is painted, and not before", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const frames: (() => void)[] = [];
  draws = (frame) => frames.push(frame);
  const { page, projects } = await visit();
  let sent = 0;
  answers[PROJECTS] = () => {
    sent += 1;
    return says([{ name: "blog" }], "a")();
  };
  const read = page.read("projects.list", {}, "never");
  await new Promise((done) => setImmediate(done));
  assert.deepEqual([sent, frames.length, projects()], [0, 1, [{ name: "shop" }]]);
  frames[0]!();
  t.mock.timers.tick(1);
  assert.deepEqual(await read, [{ name: "blog" }]);
  assert.equal(sent, 1);
});

test("rule 4: under another mark, or none, nothing is drawn", async () => {
  for (const mark of ["m2", undefined]) {
    signIn(mark);
    const { login, projects } = await visit();
    assert.deepEqual([login, projects()], [undefined, undefined]);
  }
});

test("rules 8 and 10: the first answer names another team, and all that was drawn goes, from the storage too", async () => {
  for (const answer of [says({ login: "octocat", team: "b" }, "b"), says({ message: "on no team" }, undefined, 403)]) {
    const before = entries.get(ENTRY)!;
    const { page, projects, ask } = await visit();
    const at = page.began();
    answers[ME] = answer;
    await ask("auth.whoami");
    assert.equal(page.began(), at + 1);
    assert.equal(projects(), undefined);
    assert.ok(!entries.get(ENTRY)?.includes("shop"));
    entries.set(ENTRY, before);
    assert.equal(projects(), undefined, "a tab that had news draws nothing from before it");
  }
});

test("rules 5 and 6: a 401 that clears the mark takes everything down and out of the storage", async () => {
  const { page, projects, ask } = await visit();
  answers[ME] = () => {
    signIn(undefined);
    return says({ message: "sign in" }, undefined, 401)();
  };
  await ask("auth.whoami");
  assert.equal(page.began(), 1);
  assert.equal(projects(), undefined);
  assert.equal(entries.size, 0);
});

test("a 401 that left the mark is no reason to draw what is kept again, and ask again, for good", async () => {
  const { page, ask } = await visit();
  answers[ME] = says({ message: "sign in" }, undefined, 401);
  await ask("auth.whoami");
  page.drawWhoBefore(() => assert.fail("drawn again"));
  await ask("auth.whoami");
  assert.equal(page.began(), 1);
});

test("a button's answer that names another team ends what is kept, as a page's read does", async () => {
  const { page } = await visit();
  answers[PROJECTS] = says({ message: "no" }, "b", 403);
  await assert.rejects(call("projects.create", { name: "blog", repo: "acme/blog" }), /no/);
  await settled();
  assert.equal(page.began(), 1);
  assert.equal(kept()?.team, "b");
  assert.deepEqual(kept()?.answers, {});
});

test("without a mark what comes is shown and nothing is kept", async () => {
  signIn(undefined);
  const { page } = await visit();
  answers[PROJECTS] = says([{ name: "blog" }], "a");
  assert.deepEqual(await page.read("projects.list", {}, "never"), [{ name: "blog" }]);
  await settled();
  assert.equal(entries.size, 0);
});
