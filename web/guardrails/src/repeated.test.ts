import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { repeated, type Action } from "./repeated.ts";

const times = (count: number, action: (n: number) => Action) => Array.from({ length: count }, (_, n) => action(n));

describe("the same action beside everything on a page", () => {
  it("refuses weft.sh/marketplace as it was", () => {
    const rows = times(21, () => ({ said: "Sign in to browse", leads: "https://app.weft.sh/sign-in" }));
    assert.deepEqual(repeated(rows), ['"Sign in to browse" 21 times']);
  });

  it("passes the few times a page says its one action", () => {
    assert.deepEqual(repeated(times(4, () => ({ said: "Deploy with GitHub", leads: "/start" }))), []);
  });

  it("passes rows whose buttons lead to different places, and a Copy beside each command", () => {
    assert.deepEqual(repeated(times(9, (n) => ({ said: "Install", leads: `/install/${n}` }))), []);
    assert.deepEqual(repeated(times(9, () => ({ said: "Copy", leads: "" }))), []);
  });
});
