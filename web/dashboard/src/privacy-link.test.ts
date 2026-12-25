import assert from "node:assert/strict";
import { test } from "node:test";

import { privacyPage } from "./privacy-link.ts";

test("the hosted Weft's sign-in links the privacy page", () => {
  assert.equal(privacyPage("app.weft.sh"), "https://weft.sh/privacy");
});

// A Weft somebody runs themselves sends us nothing: the page would say what is not so of theirs.
test("no other address links it", () => {
  for (const host of ["weft.example.com", "app.weft.sh.example.com", "my-app.weft.sh", "weft.sh", "localhost", ""]) {
    assert.equal(privacyPage(host), undefined, host);
  }
});
