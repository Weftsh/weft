import assert from "node:assert/strict";
import { test } from "node:test";
import { cameFrom, siteOf } from "./came-from.ts";

/** A page as a browser gives it: `referrer` is read from its kind, not from itself. */
const page = (referrer: string) =>
  Object.create({
    get referrer() {
      return referrer;
    },
  }) as { readonly referrer: string };

test("says the site a visitor came from and none of the page, to whatever asks the page", () => {
  const search = page("https://search.example/find?q=not-public-yet.example");
  assert.equal(cameFrom(search, "weft.sh"), "https://search.example/");
  assert.equal(search.referrer, "https://search.example/", "what PostHog's script reads");
  assert.equal(cameFrom(search, "weft.sh"), "https://search.example/", "read again");
});

test("keeps what a browser says of a site as it is", () => {
  for (const site of ["https://x.com/", "http://localhost:4321/", "android-app://com.google.android.gm/"]) {
    assert.equal(siteOf(site), site);
    assert.equal(siteOf(`${site}a/page?of=it#there`), site);
  }
  assert.equal(siteOf("https://x.com?q=words"), "https://x.com/");
  assert.equal(siteOf("nothing of the kind"), "");
});

test("leaves a visitor from weft.sh itself, or from nowhere, as they came", () => {
  const pricing = page("https://weft.sh/pricing");
  assert.equal(cameFrom(pricing, "weft.sh"), "");
  assert.equal(pricing.referrer, "https://weft.sh/pricing");
  assert.equal(cameFrom(page(""), "weft.sh"), "");
});
