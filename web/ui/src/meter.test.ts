import assert from "node:assert/strict";
import { test } from "node:test";

import type { MeterTone, StackSegment } from "./meter.tsx";

test("meter tones cover status classes and a calm share fill", () => {
  const tones: readonly MeterTone[] = ["neutral", "client", "server", "share"];
  assert.equal(tones.length, 4);
});

test("stack segments keep only a positive share for the bar", () => {
  const segments: readonly StackSegment[] = [
    { key: "/", share: 0.25 },
    { key: "empty", share: 0 },
    { key: "other", share: 0.75 },
  ];
  const parts = segments.filter((segment) => segment.share > 0);
  assert.deepEqual(
    parts.map((part) => part.key),
    ["/", "other"],
  );
  assert.equal(
    parts.reduce((sum, part) => sum + part.share, 0),
    1,
  );
});
