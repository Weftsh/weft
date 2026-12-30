import assert from "node:assert/strict";
import { test } from "node:test";

import { allowStep } from "./agent-tools.ts";

test("lets an agent's step run when no person need make it", () => {
  assert.equal(allowStep({}), true);
});

test("refuses a step a person must make, and tells the agent to ask them", () => {
  assert.throws(
    () => allowStep({ confirm: "Removes OLD_KEY from every environment of shop" }),
    /^Error: Needs a person: "Removes OLD_KEY from every environment of shop"\. Ask them to do it themselves/,
  );
});

test("quotes what the step does without doubling its full stop", () => {
  assert.throws(() => allowStep({ confirm: "This cannot be undone." }), /"This cannot be undone"\. Ask them/);
});
