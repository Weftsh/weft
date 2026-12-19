import assert from "node:assert/strict";
import test from "node:test";

import { buildFeedbackPayload, MESSAGE_MAX, PATH_MAX } from "./feedback.ts";

test("buildFeedbackPayload strips query string and hash and trims message", () => {
  const payload = buildFeedbackPayload("bug", "  Build logs froze  ", "/project/?token=secret#logs");
  assert.deepEqual(payload, {
    category: "bug",
    message: "Build logs froze",
    page: "/project/",
  });
});

test("buildFeedbackPayload rejects empty or whitespace-only messages", () => {
  assert.equal(buildFeedbackPayload("idea", "   ", "/servers/"), undefined);
});

test("buildFeedbackPayload caps message and path to server limits and defaults empty path to /", () => {
  const payload = buildFeedbackPayload("other", "m".repeat(MESSAGE_MAX + 50), "/" + "p".repeat(PATH_MAX + 20));
  assert.ok(payload);
  assert.equal(payload.message.length, MESSAGE_MAX);
  assert.equal(payload.page.length, PATH_MAX);

  const root = buildFeedbackPayload("idea", "Hello", "?only=query");
  assert.equal(root?.page, "/");
});
