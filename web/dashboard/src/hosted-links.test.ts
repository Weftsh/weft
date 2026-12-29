import assert from "node:assert/strict";
import { test } from "node:test";

import { hostedLinks } from "./hosted-links.ts";

test("the hosted Weft's sign-in links the terms and the privacy page", () => {
  assert.deepEqual(hostedLinks("app.weft.sh"), {
    privacy: "https://weft.sh/privacy",
    terms: "https://weft.sh/terms",
  });
});

// A Weft somebody runs themselves sends us nothing, and our terms do not cover it: the pages would say what is not so
// of theirs.
test("no other address links either", () => {
  for (const host of ["weft.example.com", "app.weft.sh.example.com", "my-app.weft.sh", "weft.sh", "localhost", ""]) {
    assert.equal(hostedLinks(host), undefined, host);
  }
});
