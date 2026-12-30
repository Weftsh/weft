import assert from "node:assert/strict";
import { test } from "node:test";

import type { AppMemory } from "@weft/sdk";

import { memoryChange, memoryLine, olderAgents, savedMemory, typed } from "./memory-words.ts";

const app = (setting: string, next: number, now?: number, server?: string): AppMemory => ({
  setting,
  next_deploy_mb: next,
  ...(now === undefined ? {} : { now_mb: now }),
  ...(server === undefined ? {} : { older_agent: server }),
});
const weft = { production: app("default", 512), previews: app("default", 256) };

test("says what each has, and what its next deploy gets where that differs", () => {
  assert.equal(memoryLine(weft), "Production 512 MB, previews 256 MB");
  assert.equal(
    memoryLine({ production: app("default", 512, 512), previews: app("default", 256, 256) }),
    "Production 512 MB, previews 256 MB",
  );
  assert.equal(
    memoryLine({ ...weft, production: app("128", 128, 512) }),
    "Production 128 MB from its next deploy (512 MB now), previews 256 MB",
  );
  assert.equal(
    memoryLine({ ...weft, previews: app("128", 128, 256) }),
    "Production 512 MB, previews 128 MB from their next deploy (256 MB now)",
  );
  assert.equal(
    memoryLine({ production: app("128", 128, 512), previews: app("128", 128, 256) }),
    "Production 128 MB from its next deploy (512 MB now), previews 128 MB from their next deploy (256 MB now)",
  );
});

test("names each server whose agent is from before memory settings once, with what to do", () => {
  const old = (server: string) => app("128", 512, 512, server);
  assert.equal(olderAgents(weft), undefined);
  const one = "srv_1's agent is from before memory settings. Update it, then deploy.";
  assert.equal(olderAgents({ ...weft, production: old("srv_1") }), one);
  assert.equal(olderAgents({ production: old("srv_1"), previews: old("srv_1") }), one);
  assert.equal(
    olderAgents({ production: old("srv_1"), previews: old("srv_2") }),
    `${one}\nsrv_2's agent is from before memory settings. Update it, then deploy.`,
  );
});

test("says what an older server that production is spread to serves it with, and promises the next deploy of its own", () => {
  const spread = { ...weft, production: { ...app("128", 128, 512, "srv_2"), older_agent_mb: 512 } };
  assert.equal(memoryLine(spread), "Production 128 MB from its next deploy (512 MB now), previews 256 MB");
  assert.equal(
    olderAgents(spread),
    "srv_2 serves production at 512 MB, as its agent is from before memory settings. Update it, then deploy.",
  );
  assert.equal(
    savedMemory(["production"], spread),
    "Saved: production gets 128 MB from its next deploy. What runs now is not restarted.",
  );
});

test("a field is empty for Weft's default, and only what was changed is sent", () => {
  assert.equal(typed("default"), "");
  assert.equal(typed("128"), "128");
  assert.equal(memoryChange("default", ""), undefined);
  assert.equal(memoryChange("128", " 128 "), undefined);
  assert.equal(memoryChange("128", " "), "default");
  assert.equal(memoryChange("default", "512"), "512");
  assert.equal(memoryChange("default", "1GB"), "1GB", "the API says what is no amount");
});

test("says what was saved, of what was changed alone", () => {
  const both = { production: app("128", 128, 512), previews: app("128", 128, 256) };
  assert.equal(
    savedMemory(["production"], both),
    "Saved: production gets 128 MB from its next deploy. What runs now is not restarted.",
  );
  assert.equal(
    savedMemory(["previews"], both),
    "Saved: previews get 128 MB from their next deploy. What runs now is not restarted.",
  );
  assert.equal(
    savedMemory(["production", "previews"], both),
    "Saved: production gets 128 MB and previews 128 MB, each from the next deploy. What runs now is not restarted.",
  );
  assert.equal(
    savedMemory(["production", "previews"], weft),
    "Saved: production gets 512 MB and previews 256 MB, each from the next deploy. What runs now is not restarted.",
  );
});

test("promises nothing of the next deploy on a server whose agent is older", () => {
  const older = { ...weft, production: app("128", 512, 512, "srv_1") };
  assert.equal(
    savedMemory(["production"], older),
    "Saved: production gets 128 MB from its first deploy after srv_1's agent is updated. What runs now is not restarted.",
  );
  assert.equal(
    savedMemory(["production", "previews"], older),
    "Saved: production gets 128 MB from its first deploy after srv_1's agent is updated, and previews get 256 MB from their next deploy. What runs now is not restarted.",
  );
});
