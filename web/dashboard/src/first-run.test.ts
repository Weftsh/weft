import assert from "node:assert/strict";
import { test } from "node:test";

import {
  dismissWorthNext,
  firstRunOf,
  showFirstRun,
  showWorthNext,
  skipFirstRun,
  type FirstRunState,
} from "./first-run.ts";

const me = { login: "octocat", operator: false };
const empty: FirstRunState = { step: "server", live: false, hasServer: false, hasProject: false };

function memory(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear: () => map.clear(),
    getItem: (k) => map.get(k) ?? null,
    key: (i) => [...map.keys()][i] ?? null,
    removeItem: (k) => {
      map.delete(k);
    },
    setItem: (k, v) => {
      map.set(k, v);
    },
  };
}

test("firstRunOf walks server → repo → deploy → live from real lists", () => {
  assert.equal(firstRunOf([], []).step, "server");
  assert.equal(firstRunOf([{ id: "srv_1" } as never], []).step, "repo");
  assert.equal(
    firstRunOf([{ id: "srv_1" } as never], [{ name: "shop", production: undefined } as never]).step,
    "deploy",
  );
  assert.equal(
    firstRunOf([{ id: "srv_1" } as never], [{ name: "shop", production: { id: "d1" } } as never]).step,
    "live",
  );
  assert.equal(
    firstRunOf(
      [{ id: "srv_1" } as never],
      [{ name: "shop", production: { id: "d1" }, taken_down: { said: "x" } } as never],
    ).live,
    false,
  );
});

test("until the servers have answered no step is next, and which card is due is known all the same", () => {
  const live = { name: "shop", production: { id: "d1" } } as never;
  assert.deepEqual(firstRunOf(undefined, []), { live: false, hasProject: false });
  assert.deepEqual(firstRunOf(undefined, [live]), { live: true, hasProject: true });
  assert.equal(showFirstRun(firstRunOf(undefined, []), me, memory()), true);
  assert.equal(showWorthNext(firstRunOf(undefined, [live]), me, memory()), true);
});

test("skipFirstRun hides the guided card until a live project would replace it", () => {
  const storage = memory();
  assert.equal(showFirstRun(empty, me, storage), true);
  skipFirstRun(me, storage);
  assert.equal(showFirstRun(empty, me, storage), false);
  assert.equal(showFirstRun({ ...empty, live: true }, me, storage), false);
});

test("worth doing next shows only once live, and dismiss sticks per login", () => {
  const storage = memory();
  const live = { ...empty, live: true, step: "live" as const };
  assert.equal(showWorthNext(empty, me, storage), false);
  assert.equal(showWorthNext(live, me, storage), true);
  dismissWorthNext(me, storage);
  assert.equal(showWorthNext(live, me, storage), false);
  assert.equal(showWorthNext(live, { login: "monalisa", operator: false }, storage), true);
});
