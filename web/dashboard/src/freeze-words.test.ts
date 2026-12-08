import assert from "node:assert/strict";
import { test } from "node:test";

import { freezes, previewChoices, productionChange, productionChoice, savedFreeze } from "./freeze-words.ts";

const weft = {
  previews: "default",
  production: "default",
  previews_after_minutes: 15,
  default_previews_after_minutes: 15,
};

test("says when each environment freezes, in one line", () => {
  assert.equal(freezes(weft), "Previews freeze after 15 idle minutes; production stays on.");
  assert.equal(freezes({ previews: "never", production: "default" }), "Previews and production stay on.");
  assert.equal(
    freezes({ previews: "never", production: "1", production_after_minutes: 1 }),
    "Previews stay on; production freezes after 1 idle minute.",
  );
  assert.equal(
    freezes({ ...weft, production: "15", production_after_minutes: 15 }),
    "Previews and production freeze after 15 idle minutes.",
  );
  assert.equal(
    freezes({ ...weft, production: "45", production_after_minutes: 45 }),
    "Previews freeze after 15 idle minutes; production after 45 idle minutes.",
  );
});

test("says a change applies at once", () => {
  assert.equal(
    savedFreeze({ previews: "never", production: "default" }),
    "Saved: from now, previews and production stay on.",
  );
});

test("names Weft's default for previews as it is on this platform, whatever the project chose", () => {
  assert.equal(previewChoices({ ...weft, previews: "never" })[0].label, "Weft's default: after 15 idle minutes");
  assert.equal(previewChoices({ previews: "default", production: "default" })[0].label, "Weft's default: always on");
});

test("leaves production as it was while it stays on, and goes back to Weft's default from minutes", () => {
  assert.equal(productionChoice("never"), "on");
  assert.equal(productionChoice("default"), "on");
  assert.equal(productionChoice("30"), "minutes");
  assert.equal(productionChange("never", "on", ""), undefined);
  assert.equal(productionChange("default", "on", ""), undefined);
  assert.equal(productionChange("30", "on", ""), "default");
  assert.equal(productionChange("default", "minutes", "45"), "45");
});
