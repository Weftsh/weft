import assert from "node:assert/strict";
import { test } from "node:test";

import { keepErrors } from "./early-errors.ts";

/** A page, and what is told to whoever begins to listen on it as PostHog does. */
function page() {
  const window = new EventTarget();
  Object.assign(globalThis, { window });
  const told: Event[] = [];
  const listen = () => {
    for (const kind of ["error", "unhandledrejection"]) window.addEventListener(kind, (event) => told.push(event));
  };
  const happens = (kind: string) => {
    const event = new Event(kind);
    window.dispatchEvent(event);
    return event;
  };
  return { listen, happens, told };
}

test("tells each error and rejection of before once, in their order, and those of after once", () => {
  const { listen, happens, told } = page();
  const again = keepErrors();
  const before = [happens("error"), happens("unhandledrejection")];
  listen();
  again();
  assert.deepEqual(told, before);
  const after = happens("error");
  again();
  assert.deepEqual(told, [...before, after]);
});

test("keeps the first 10 and drops the eleventh", () => {
  const { listen, happens, told } = page();
  const again = keepErrors();
  const all = Array.from({ length: 11 }, () => happens("error"));
  listen();
  again();
  assert.equal(told.length, 10);
  assert.ok(told.every((event, i) => event === all[i]));
});
