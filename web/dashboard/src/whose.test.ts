import assert from "node:assert/strict";
import { test } from "node:test";

import { arrived, drew, looked, type Question, type Tab } from "./whose.ts";

/** A tab told of team `a` by its fifth question. */
const TAB: Tab = { mark: "m1", began: 0, told: { team: "a", at: 5 } };
const UNTOLD: Tab = { mark: "m1", began: 0 };

const question = (at: number, more: Partial<Question> = {}): Question => ({
  id: "projects.list",
  at,
  under: "m1",
  began: 0,
  ...more,
});
const who = (at: number) => question(at, { id: "auth.whoami" });
const from = (team?: string, status = 200, body: unknown = {}) => ({ team, status, body });

test("rule 8: the newest question's answer names another team, and the tab begins afresh as that one's", () => {
  const { tab, takes } = arrived(TAB, question(6), from("b"), "m1");
  assert.deepEqual(tab, { mark: "m1", began: 1, told: { team: "b", at: 6 } });
  assert.ok(takes);
  assert.equal(arrived(TAB, question(6), from("b", 404), "m1").tab.began, 1, "a refusal names it as well");
  assert.equal(arrived(TAB, who(6), from(undefined, 200, { team: "b" }), "m1").tab.began, 1, "and so does a body");
  assert.equal(arrived(TAB, question(6), from("a"), "m1").tab.began, 0, "the same team is no news");
});

test("rule 8: the first answer a tab gets says which team it is, with nothing of another to take down", () => {
  const { tab, takes } = arrived(UNTOLD, question(2), from("b"), "m1");
  assert.deepEqual(tab, { mark: "m1", began: 0, told: { team: "b", at: 2 } });
  assert.ok(takes);
  assert.equal(arrived(tab, who(1), from("a"), "m1").takes, false, "rule 7 holds from then on");
});

test("rule 7: an older question's answer of another team is dropped and takes nothing down", () => {
  assert.deepEqual(arrived(TAB, question(4), from("b"), "m1"), { tab: TAB, takes: false });
  assert.deepEqual(
    arrived(TAB, who(4), from(undefined, 403), "m1"),
    { tab: TAB, takes: false },
    "nor does an old none",
  );
  assert.deepEqual(arrived(TAB, question(4), from("a"), "m1"), { tab: TAB, takes: true }, "one of this team is shown");
});

test("rule 9: a 403 from auth.whoami says there is no team, and one from anything else says nothing", () => {
  const { tab, takes } = arrived(TAB, who(6), from(undefined, 403), "m1");
  assert.deepEqual(tab, { mark: "m1", began: 1, told: { team: null, at: 6 } });
  assert.ok(takes, "it is what the person is shown");
  assert.deepEqual(arrived(TAB, question(6), from(undefined, 403), "m1"), { tab: TAB, takes: true });
});

test("a 401 from auth.whoami drops everything whatever the mark says, once, and one from anything else nothing", () => {
  for (const mark of ["m1", "m2", undefined]) {
    const { tab, takes } = arrived(TAB, who(1), from(undefined, 401), mark);
    assert.deepEqual(tab, { mark, began: 1 });
    assert.ok(takes);
    assert.equal(arrived(tab, who(7), from(undefined, 401), mark).tab.began, 1, "asked again, it is no news");
  }
  assert.deepEqual(arrived(TAB, question(6), from(undefined, 401), "m1"), { tab: TAB, takes: true });
});

test("rule 2: an answer asked for under another mark is dropped, and with none then and none now it is shown", () => {
  assert.deepEqual(arrived(TAB, question(6), from("b"), "m2"), { tab: { mark: "m2", began: 1 }, takes: false });
  assert.deepEqual(arrived(TAB, question(6), from("a"), undefined), {
    tab: { mark: undefined, began: 1 },
    takes: false,
  });
  const markless: Tab = { mark: undefined, began: 0 };
  assert.ok(arrived(markless, question(1, { under: undefined }), from("a"), undefined).takes);
});

test("rule 5: a tab that finds another mark, or none where it had one, forgets its team", () => {
  assert.equal(looked(TAB, "m1"), TAB);
  assert.deepEqual(looked(TAB, "m2"), { mark: "m2", began: 1 });
  assert.deepEqual(looked(TAB, undefined), { mark: undefined, began: 1 });
});

test("an answer that names no team is shown, unless the tab began afresh since it was asked for", () => {
  assert.deepEqual(arrived(TAB, question(4), from(), "m1"), { tab: TAB, takes: true });
  const { tab } = arrived(TAB, who(6), from("b"), "m1");
  assert.deepEqual(arrived(tab, question(7), from(), "m1"), { tab, takes: false }, "asked before the word came");
  assert.ok(arrived(tab, question(8, { began: 1 }), from(), "m1").takes);
});

test("rule 8: the first answer takes down what was drawn of another team before it, and a 401 all of it", () => {
  const drawn = drew(UNTOLD, "a");
  assert.equal(arrived(drawn, question(1), from("a"), "m1").tab.began, 0, "the same team is no news");
  assert.equal(arrived(drawn, question(1), from("b"), "m1").tab.began, 1);
  assert.equal(arrived(drawn, who(1), from(undefined, 403), "m1").tab.began, 1);
  assert.equal(arrived(drawn, who(1), from(undefined, 401), "m1").tab.began, 1);
  assert.equal(drew(TAB, "b"), TAB, "a tab that was told its team draws no other's");
});
