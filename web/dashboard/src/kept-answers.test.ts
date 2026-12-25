// Holds what is kept in the browser to the model `KeptAnswers` (specs/tla), rule by rule as specs/README.md numbers
// them under "What the dashboard has to keep": two tabs, one storage, one lock. Then what the storage may do to it.

import assert from "node:assert/strict";
import { test } from "node:test";

import { drawKept, ENTRY, type Browser } from "./kept-draw.ts";
import { keepAnswer, MOST, sweepKept, type Came } from "./kept-write.ts";

// The browser's own lock fits what is asked of one.
type Fits<T extends Browser["locks"]> = T;
export type BrowsersOwn = Fits<LockManager>;

/** One browser: what its tabs share. Its storage may be touched for writing only while the lock is held. */
function browser() {
  const entries = new Map<string, string>();
  const waiting: (() => void)[] = [];
  const it = { mark: "mark-1" as string | undefined, now: 1000, held: false, holds: true, room: Infinity };
  const written = () => assert.ok(it.held, "written without the lock");
  const storage = {
    getItem: (key: string) => entries.get(key) ?? null,
    setItem: (key: string, text: string) => {
      written();
      if (text.length > it.room) throw new DOMException("full", "QuotaExceededError");
      entries.set(key, text);
    },
    removeItem: (key: string) => {
      written();
      entries.delete(key);
    },
  } as Storage;
  const locks = {
    request: async (_name: string, step: () => void) => {
      if (!it.holds) await new Promise<void>((granted) => waiting.push(granted));
      it.held = true;
      try {
        step();
      } finally {
        it.held = false;
      }
    },
  };
  const tab = (over: Partial<Browser> = {}): Browser => ({
    storage,
    locks,
    now: () => it.now,
    mark: () => it.mark,
    shape: "shape-1",
    ...over,
  });
  return Object.assign(it, { entries, waiting, tab });
}

const named = (name: string) => [{ name }];
const projects = (team: string | null, at: number, over: Partial<Came> = {}): Came => ({
  id: "projects.list",
  inputs: {},
  data: named(`${team}'s at ${at}`),
  team,
  mark: "mark-1",
  at,
  ...over,
});
const whoami = (team: string | null, at: number): Came => projects(team, at, { id: "auth.whoami", data: { team } });
const drawn = (tab: Browser, told?: string | null) => drawKept("projects.list", {}, tab, told);
const found = (team: string, at: number) => ({ at, data: named(`${team}'s at ${at}`) });

test("rule 1: an answer is kept under the mark read before it was asked, with its team and the time it was asked", async () => {
  const one = browser();
  await keepAnswer(projects("acme", 5), one.tab());
  assert.deepEqual(drawn(one.tab()), found("acme", 5));
  assert.deepEqual(JSON.parse(one.entries.get(ENTRY)!), {
    mark: "mark-1",
    team: "acme",
    at: 5,
    shape: "shape-1",
    answers: { "projects.list {}": found("acme", 5) },
  });
});

test("rule 1: what was kept before the same person signed in again is not drawn (must-fail-login)", async () => {
  const one = browser();
  await keepAnswer(projects("acme", 5), one.tab());
  one.mark = "mark-2";
  assert.equal(drawn(one.tab()), undefined);
  await keepAnswer(projects("acme", 6), one.tab());
  assert.equal(one.entries.size, 0, "an answer asked for under the old mark is not kept, and the old ones go");
});

test("rule 1: without a mark, or without a team, no answer is kept", async () => {
  const one = browser();
  await keepAnswer(projects(null, 5), one.tab());
  assert.deepEqual(JSON.parse(one.entries.get(ENTRY)!).answers, {});
  one.mark = undefined;
  await keepAnswer(projects("acme", 6, { mark: undefined }), one.tab());
  assert.equal(one.entries.size, 0);
});

test("rule 3: an older answer that waited for the lock gives way to the newer one (must-fail-unlocked)", async () => {
  const one = browser();
  one.holds = false;
  const older = keepAnswer(projects("acme", 5), one.tab());
  one.holds = true;
  await keepAnswer(projects("acme", 6), one.tab());
  one.waiting.forEach((grant) => grant());
  await older;
  assert.deepEqual(drawn(one.tab()), found("acme", 6));
});

test("rule 3: two tabs' answers to different questions are both kept", async () => {
  const one = browser();
  one.holds = false;
  const both = [
    keepAnswer(projects("acme", 5), one.tab()),
    keepAnswer(
      projects("acme", 6, { id: "projects.get", inputs: { name: "shop" }, data: { name: "shop" } }),
      one.tab(),
    ),
  ];
  one.waiting.forEach((grant) => grant());
  await Promise.all(both);
  assert.deepEqual(drawn(one.tab()), found("acme", 5));
  assert.deepEqual(drawKept("projects.get", { name: "shop" }, one.tab()), { at: 6, data: { name: "shop" } });
  assert.equal(drawKept("projects.get", { name: "blog" }, one.tab()), undefined);
});

test("rule 3: in a browser without a lock nothing is kept, and what was there goes", async () => {
  const one = browser();
  await keepAnswer(projects("acme", 5), one.tab());
  one.held = true;
  assert.equal(await keepAnswer(projects("acme", 6), one.tab({ locks: undefined })), false);
  assert.equal(one.entries.size, 0);
});

test("rule 4: only what is of the mark and of the team the tab was told is drawn", async () => {
  const one = browser();
  await keepAnswer(projects("acme", 5), one.tab());
  assert.deepEqual(drawn(one.tab(), "acme"), found("acme", 5));
  assert.equal(drawn(one.tab(), "other"), undefined);
  assert.equal(drawn(one.tab(), null), undefined, "told that it is on no team");
  one.mark = undefined;
  assert.equal(drawn(one.tab()), undefined, "no mark");
});

test("rule 6: whichever page is opened next removes what a tab kept after the sign-out (must-fail-signer)", async () => {
  const one = browser();
  const late = one.tab({ mark: () => "mark-1" });
  for (const next of [undefined, "mark-2"]) {
    one.mark = next;
    await keepAnswer(projects("acme", 5), late);
    assert.equal(one.entries.size, 1, "written just after it");
    await sweepKept(one.tab());
    assert.equal(one.entries.size, 0);
  }
});

test("rule 6: what is kept under the browser's own mark stays", async () => {
  const one = browser();
  await keepAnswer(projects("acme", 5), one.tab());
  await sweepKept(one.tab());
  assert.deepEqual(drawn(one.tab()), found("acme", 5));
});

test("rule 10: a newer word of another team, or of none, removes the old team's answers, and no late answer brings them back (must-fail-forgotten)", async () => {
  for (const team of ["other", null]) {
    const one = browser();
    await keepAnswer(projects("acme", 5), one.tab());
    await keepAnswer(whoami(team, 7), one.tab());
    assert.ok(!one.entries.get(ENTRY)!.includes("acme"));
    await keepAnswer(projects("acme", 6), one.tab());
    assert.equal(drawn(one.tab()), undefined);
    assert.ok(!one.entries.get(ENTRY)!.includes("acme"));
  }
});

test("rule 10: an answer older than the word is kept if it is of the team the word names", async () => {
  const one = browser();
  await keepAnswer(whoami("acme", 7), one.tab());
  await keepAnswer(projects("acme", 6), one.tab());
  assert.deepEqual(drawn(one.tab(), "acme"), found("acme", 6));
});

test("rule 10: the word of an operation that is not kept counts, and its answer is not kept", async () => {
  const one = browser();
  await keepAnswer(projects("acme", 5), one.tab());
  await keepAnswer(projects("other", 6, { id: "env.pull", data: "hidden" }), one.tab());
  assert.equal(drawn(one.tab()), undefined);
  assert.ok(!one.entries.get(ENTRY)!.includes("hidden"));
});

test("rule 10: the word of a refusal counts, and the refusal is not kept as the answer", async () => {
  const one = browser();
  await keepAnswer(projects("acme", 5), one.tab());
  await keepAnswer(projects("acme", 6, { data: undefined }), one.tab());
  assert.deepEqual(drawn(one.tab()), found("acme", 5), "the same team's: the last answer stays");
  await keepAnswer(projects("other", 7, { data: undefined }), one.tab());
  assert.ok(!one.entries.get(ENTRY)!.includes("acme"));
  assert.equal(drawn(one.tab()), undefined);
});

test("rule 10: of two teams named in one moment neither is kept", async () => {
  const one = browser();
  await keepAnswer(projects("acme", 5), one.tab());
  for (const team of ["other", "acme"]) {
    await keepAnswer(projects(team, 5), one.tab());
    assert.equal(drawn(one.tab()), undefined);
  }
  await keepAnswer(projects("other", 6), one.tab());
  assert.deepEqual(drawn(one.tab()), found("other", 6));
});

test("rule 10: the word holds for a tab that knows another shape", async () => {
  const one = browser();
  await keepAnswer(whoami("other", 7), one.tab());
  await keepAnswer(projects("acme", 6), one.tab({ shape: "shape-2" }));
  assert.equal(drawn(one.tab({ shape: "shape-2" })), undefined);
});

test("what was kept under another shape is not drawn, and goes at the next write", async () => {
  const one = browser();
  await keepAnswer(projects("acme", 5), one.tab());
  const newer = one.tab({ shape: "shape-2" });
  assert.equal(drawn(newer), undefined);
  await keepAnswer(whoami("acme", 6), newer);
  assert.ok(!one.entries.get(ENTRY)!.includes("acme's at 5"));
});

test("a kept time ahead of the clock is as if nothing was kept", async () => {
  const one = browser();
  await keepAnswer(projects("acme", 900), one.tab());
  one.now = 100;
  assert.equal(drawn(one.tab()), undefined);
  await keepAnswer(projects("acme", 90), one.tab());
  assert.deepEqual(drawn(one.tab()), found("acme", 90));
  await keepAnswer(projects("acme", 800), one.tab());
  assert.deepEqual(drawn(one.tab()), found("acme", 90), "one asked for before the clock was put back is not kept");
  await keepAnswer(projects("other", 800), one.tab());
  assert.equal(one.entries.size, 0, "nor is anything, once it names another team");
});

const page = (name: string, at: number, length: number) =>
  projects("acme", at, { id: "projects.get", inputs: { name }, data: { name: "x".repeat(length) } });
const holds = (tab: Browser, names: string[]) =>
  names.filter((name) => drawKept("projects.get", { name }, tab) !== undefined).join("");

test("at most a million characters are kept, and the answers kept longest ago go first", async () => {
  const one = browser();
  for (const [name, at] of Object.entries({ b: 2, a: 1, c: 3 })) await keepAnswer(page(name, at, 300_000), one.tab());
  assert.equal(holds(one.tab(), ["a", "b", "c"]), "abc");
  await keepAnswer(page("d", 4, 300_000), one.tab());
  assert.equal(holds(one.tab(), ["a", "b", "c", "d"]), "bcd");
  // Filled to the last character, and one past it.
  const spare = MOST - ENTRY.length - one.entries.get(ENTRY)!.length;
  await keepAnswer(page("d", 4, 300_000 + spare), one.tab());
  assert.equal(ENTRY.length + one.entries.get(ENTRY)!.length, MOST);
  assert.equal(holds(one.tab(), ["b", "c", "d"]), "bcd");
  await keepAnswer(page("d", 4, 300_001 + spare), one.tab());
  assert.equal(holds(one.tab(), ["b", "c", "d"]), "cd");
});

test("an answer larger than all that may be kept is not kept, and the others stay", async () => {
  const one = browser();
  await keepAnswer(page("a", 1, 10), one.tab());
  await keepAnswer(page("b", 2, MOST), one.tab());
  assert.equal(holds(one.tab(), ["a", "b"]), "a");
});

test("where storage is missing or refused nothing is drawn and nothing is thrown", async () => {
  const refuse = () => {
    throw new DOMException("refused", "SecurityError");
  };
  const refused = { getItem: refuse, setItem: refuse, removeItem: refuse } as unknown as Storage;
  for (const storage of [undefined, refused]) {
    for (const locks of [browser().tab().locks, undefined, { request: refuse }]) {
      const tab = browser().tab({ storage, locks });
      await sweepKept(tab);
      await keepAnswer(projects("acme", 5), tab);
      assert.equal(drawn(tab), undefined);
    }
  }
});

test("where storage is full the word on the team is kept without the answers, or nothing is", async () => {
  const one = browser();
  await keepAnswer(projects("acme", 5), one.tab());
  one.room = 90;
  await keepAnswer(projects("other", 7), one.tab());
  assert.deepEqual(JSON.parse(one.entries.get(ENTRY)!).answers, {});
  await keepAnswer(projects("acme", 6), one.tab());
  assert.equal(drawn(one.tab()), undefined, "the word holds");
  one.room = 0;
  await keepAnswer(projects("other", 8), one.tab());
  assert.equal(one.entries.size, 0);
});

test("what cannot be read is as if nothing was kept, and is written over", async () => {
  const half = '{"mark":"mark-1","team":"acme","at":5,"shape":"shape-1"';
  for (const text of [
    "",
    "{",
    "null",
    "5",
    "[]",
    "{}",
    half,
    `${half}}`,
    `${half},"answers":null}`,
    `${half},"answers":5}`,
  ]) {
    const one = browser();
    one.entries.set(ENTRY, text);
    assert.equal(drawn(one.tab()), undefined, text);
    await keepAnswer(projects("acme", 6), one.tab());
    assert.deepEqual(drawn(one.tab()), found("acme", 6), text);
  }
});
