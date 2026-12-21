import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { UA_BUTTON_FACE } from "./buttons.ts";
import { GUARDRAIL_VIEWPORTS } from "./viewports.ts";

describe("guardrail constants", () => {
  it("names Chromium's ButtonFace gray", () => {
    assert.equal(UA_BUTTON_FACE, "rgb(239, 239, 239)");
  });

  it("covers the five required widths", () => {
    assert.deepEqual([...GUARDRAIL_VIEWPORTS], [375, 390, 414, 768, 1280]);
  });
});
