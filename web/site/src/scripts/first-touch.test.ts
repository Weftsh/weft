import assert from "node:assert/strict";
import { test } from "node:test";
import { firstTouch, forget, type Store } from "./first-touch.ts";

const DAY = 24 * 60 * 60 * 1000;
const X = "https://x.com/weft/status/1";

/** A browser's storage, as `Object.keys` and the script see it. */
function storage(held: Record<string, string> = {}): Storage {
  const methods = {
    getItem: (name: string) => (Object.hasOwn(held, name) ? held[name] : null),
    setItem: (name: string, value: string) => void (held[name] = value),
    removeItem: (name: string) => void delete held[name],
  };
  return new Proxy(held, { get: (_, name) => Reflect.get(methods, name) }) as unknown as Storage;
}

const refused = (): never => {
  throw new DOMException("The operation is insecure.", "SecurityError");
};

test("keeps the first source for 90 days, which no later visit without a campaign makes longer", () => {
  const kept = storage();
  const store = () => kept;
  const first = { utm_source: "x", utm_campaign: "launch", ref: X };
  assert.deepEqual(firstTouch("?utm_source=x&utm_campaign=launch&other=1", X, store, 0), first);
  assert.deepEqual(firstTouch("", "", store, 45 * DAY), first);
  assert.deepEqual(firstTouch("?team_seats=3", "https://news.example/", store, 90 * DAY - 1), first);
  assert.deepEqual(firstTouch("", "", store, 90 * DAY), {});
  assert.deepEqual(Object.keys(kept), [], "and it is removed");
});

test("a campaign takes the place of all that was kept, and starts the 90 days again", () => {
  const kept = storage();
  const store = () => kept;
  firstTouch("?utm_source=x&utm_campaign=launch", X, store, 0);
  assert.deepEqual(firstTouch("?utm_source=hn", "", store, 80 * DAY), { utm_source: "hn" });
  assert.deepEqual(firstTouch("", X, store, 169 * DAY), { utm_source: "hn" });
});

test("keeps where a visitor came from without a campaign, and nothing when nothing says it", () => {
  const kept = storage();
  assert.deepEqual(
    firstTouch("", "", () => kept, 0),
    {},
  );
  assert.deepEqual(Object.keys(kept), []);
  assert.deepEqual(
    firstTouch("", X, () => kept, 1),
    { ref: X },
  );
  assert.deepEqual(
    firstTouch("", "", () => kept, 2),
    { ref: X },
  );
});

test("reads as none, and removes, what it did not write or what says it is from a time to come", () => {
  const later = JSON.stringify({ at: DAY, source: { utm_source: "x" } });
  for (const text of ["{", "null", '"x"', '{"utm_source":"x"}', '{"at":0}', '{"at":"0","source":{}}', later]) {
    const kept = storage({ "weft:first-touch": text });
    assert.deepEqual(
      firstTouch("", "", () => kept, 1),
      {},
      text,
    );
    assert.deepEqual(Object.keys(kept), [], text);
  }
});

test("says what this page knows where the browser refuses storage", () => {
  const full: Store = () => ({ ...storage(), getItem: () => null, setItem: refused, removeItem: refused });
  for (const store of [refused, full]) {
    assert.deepEqual(firstTouch("?utm_source=x", X, store, 0), { utm_source: "x", ref: X });
    assert.deepEqual(firstTouch("", "", store, 0), {});
  }
});

test("forgets the source and all of PostHog's, its cookie where it really sits, and nothing else", () => {
  const local = storage({ "weft:first-touch": "{}", ph_phc_a_posthog: "{}", ph_debug: "true", theme: "dark" });
  const session = storage({ "weft:first-touch": "{}", ph_phc_a_window_id: '"1"', open: "1" });
  const set: string[] = [];
  const page = {
    get cookie() {
      return "weft_ref=a1b2c3d4; ph_phc_a_posthog=%7B%22a%22%3A1%7D";
    },
    set cookie(value) {
      set.push(value);
    },
  };
  forget([refused, () => local, () => session], page, "weft.sh");
  assert.deepEqual([Object.keys(local), Object.keys(session)], [["theme"], ["open"]]);
  const expired = "ph_phc_a_posthog=;path=/;max-age=0";
  assert.deepEqual(set, [expired, `${expired};domain=.weft.sh`]);
});
