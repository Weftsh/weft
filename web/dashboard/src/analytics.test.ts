import assert from "node:assert/strict";
import { test } from "node:test";

import type { WhoAmI } from "@weft/sdk";

import {
  environmentOf,
  identifyOnce,
  mayBeJoined,
  settingsOf,
  startOptions,
  tagsOf,
  type PostHogLike,
} from "./analytics.ts";

const KEY = `phc_${"a".repeat(40)}`;

test("no key baked in, or one that is not a key, sends nothing anywhere", () => {
  assert.equal(settingsOf({}), undefined);
  assert.equal(settingsOf({ PUBLIC_POSTHOG_KEY: "" }), undefined);
  assert.equal(settingsOf({ PUBLIC_POSTHOG_KEY: "not-a-key" }), undefined);
  assert.deepEqual(settingsOf({ PUBLIC_POSTHOG_KEY: KEY }), {
    key: KEY,
    host: "https://us.i.posthog.com",
    release: "development",
  });
  assert.deepEqual(
    settingsOf({ PUBLIC_POSTHOG_KEY: KEY, PUBLIC_POSTHOG_HOST: "https://eu.i.posthog.com", PUBLIC_RELEASE: "1.2.3+abc" }),
    { key: KEY, host: "https://eu.i.posthog.com", release: "1.2.3+abc" },
  );
});

test("a joined visitor's id is kept in a cookie on the root domain; an unjoined one is kept nowhere", () => {
  const settings = settingsOf({ PUBLIC_POSTHOG_KEY: KEY })!;
  const joined = startOptions(settings, true);
  assert.equal(joined.cross_subdomain_cookie, true);
  assert.ok(!("persistence" in joined));
  const unjoined = startOptions(settings, false);
  assert.equal(unjoined.persistence, "memory");
  assert.ok(!("cross_subdomain_cookie" in unjoined));
  assert.equal(unjoined.advanced_disable_feature_flags, true);
});

test("every event says its product, surface, environment and release", () => {
  assert.deepEqual(tagsOf("app.weft.sh", "1.2.3+abc"), {
    product: "weft",
    source: "weft-frontend",
    surface: "dashboard",
    app: "weft",
    environment: "production",
    release: "1.2.3+abc",
  });
  assert.equal(environmentOf("app.weft.sh"), "production");
  assert.equal(environmentOf("localhost"), "development");
  assert.equal(environmentOf("127.0.0.1"), "development");
  assert.equal(environmentOf("weft-git-branch.example"), "preview");
});

test("who may be joined follows the site's rule (decision 0028)", () => {
  assert.equal(mayBeJoined("America/New_York"), true);
  assert.equal(mayBeJoined("Europe/London"), false);
  assert.equal(mayBeJoined("Europe/Berlin"), false);
  assert.equal(mayBeJoined("Atlantic/Reykjavik"), false);
  assert.equal(mayBeJoined("UTC"), false);
  assert.equal(mayBeJoined(undefined), false);
});

function fakePostHog(): { posthog: PostHogLike; identified: string[] } {
  const identified: string[] = [];
  return {
    identified,
    posthog: {
      init: () => undefined,
      register: () => undefined,
      identify: (id: string) => identified.push(id),
    },
  };
}

const ME: WhoAmI = { operator: false, analytics_id: "123456789" };

test("identify joins the visitor to the team, once per team, and only for one who may be joined", () => {
  const { posthog, identified } = fakePostHog();
  const already = new Set<string>();
  assert.equal(identifyOnce(posthog, ME, true, already), true);
  assert.equal(identifyOnce(posthog, ME, true, already), false, "the same team is not identified twice");
  assert.deepEqual(identified, ["123456789"]);
  assert.equal(identifyOnce(posthog, ME, false, new Set()), false, "one who may not be joined is not identified");
  assert.equal(identifyOnce(posthog, { operator: false }, true, new Set()), false, "no analytics id, no identify");
  assert.equal(identifyOnce(posthog, undefined, true, new Set()), false, "nobody signed in, no identify");
  assert.deepEqual(identified, ["123456789"]);
});
