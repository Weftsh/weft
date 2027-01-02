// The site's script as a page runs it, with a stand-in for PostHog: the scenarios' site is built without a key, so in
// them PostHog never starts.

import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import { afterEach, mock, test } from "node:test";

const KEY = `phc_${"a".repeat(40)}`;
const ID = "019b5400-7c1a-7d3e-9f42-5b8e0c6a1d27";
const SIGN_IN = "https://app.weft.sh/v1/auth/github";

const given: { key: string; load: () => unknown } = { key: "", load: () => undefined };
Object.assign(globalThis, { given });

/** What the script imports that Node cannot read as it stands, or that a test gives in its place. */
const INSTEAD: Record<string, string> = {
  "../config":
    "export const POSTHOG_KEY = given.key; export const POSTHOG_HOST = 'https://posthog.test'; export const RELEASE = '0.0.0+test';",
  "../content": "export const CTA_EVENT = 'cta_click';",
  "posthog-js": "export default await given.load();",
};
let run = 0;
/** The runs in which the script itself asked for PostHog. */
const asked: number[] = [];
registerHooks({
  resolve(name, from, next) {
    if (name === "posthog-js" && from.parentURL?.endsWith(`/analytics.ts?${run}`)) asked.push(run);
    const instead = INSTEAD[name];
    // Each run has modules of its own: `given` differs.
    if (instead) return { url: `data:text/javascript,${encodeURIComponent(instead)}//${run}`, shortCircuit: true };
    return next(/^\.\/[\w-]+$/.test(name) ? `${name}.ts` : name, from);
  },
});

afterEach(() => {
  mock.restoreAll();
  moment = LOADED;
});

/** How far the page is, and what runs once the browser is idle: at once, unless a test holds it back. */
const LOADED = { readyState: "complete", idle: (then: () => void) => then() };
let moment = LOADED;

/** Opens a page in the time zone `timeZone`: its one link to sign-in, what PostHog was started with, its headline, which
 *  a flag that is on would re-word, and the flags that were read. */
async function opened(
  timeZone: string,
  key: string,
  load: (posthog: object) => unknown,
  flags?: object,
  at = "https://weft.sh/?utm_source=x",
) {
  const started: Record<string, unknown>[] = [];
  const registered: Record<string, unknown>[] = [];
  const read: string[] = [];
  const headline = { dataset: { experiment: "headline" }, querySelector: () => null, textContent: "As built" };
  const posthog = {
    init: (_: string, options: Record<string, unknown>) => started.push(options),
    get_distinct_id: () => ID,
    register: (properties: Record<string, unknown>) => registered.push(properties),
    capture: () => undefined,
    onFeatureFlags: (then: () => void) => then(),
    getFeatureFlag: (flag: string) => read.push(flag),
    getFeatureFlagPayload: () => ({ text: "From the flag" }),
  };
  Object.assign(given, { key, load: () => load(posthog) });
  mock.method(Intl, "DateTimeFormat", () => ({ resolvedOptions: () => ({ timeZone }) }));
  const link = { href: SIGN_IN };
  const page = new URL(at);
  Object.assign(globalThis, {
    window: Object.assign(new EventTarget(), { requestIdleCallback: moment.idle, __WEFT_FLAGS__: flags }),
    location: page,
    localStorage: undefined,
    sessionStorage: undefined,
    document: {
      ...{ cookie: "", referrer: "https://news.example/", readyState: moment.readyState },
      querySelectorAll: (selector: string) =>
        ({ "a[data-signup]": [link], "[data-experiment]": [headline] })[selector] ?? [],
      addEventListener: () => undefined,
    },
  });
  run += 1;
  await import(`./analytics.ts?${run}`);
  return { link, started, registered, headline, read };
}

/** Lets the script's own import of PostHog end: the same module is imported here, and ends for both at once. */
async function settled() {
  await import("posthog-js").catch(() => undefined);
  await new Promise((done) => setImmediate(done));
}
const NOW = `${SIGN_IN}?utm_source=x&ref=https%3A%2F%2Fnews.example%2F`;

test("carries PostHog's id for the visitor on the links to sign-in once it has loaded, and not before", async () => {
  let arrives = (_: object) => undefined as void;
  const loading = Promise.withResolvers<void>();
  const { link, started } = await opened("America/New_York", KEY, (posthog) => {
    loading.resolve();
    return new Promise((then) => (arrives = () => then(posthog)));
  });
  await loading.promise;
  await new Promise((done) => setImmediate(done));
  assert.deepEqual([link.href, started.length], [NOW, 0]);
  arrives({});
  await settled();
  assert.equal(link.href, `${NOW}&visitor=${ID}`);
  assert.equal(started.length, 1);
  assert.ok(!("persistence" in (started[0] ?? {})), "PostHog keeps its id as it does by default");
  assert.ok(!("advanced_disable_feature_flags" in (started[0] ?? {})), "PostHog asks for the flags");
});

test("leaves the links as they are where there is no key, or PostHog is blocked", async () => {
  const { link } = await opened("America/New_York", "", () => undefined);
  await settled();
  assert.deepEqual([link.href, asked.includes(run)], [NOW, false]);

  const unhandled = mock.fn();
  const others = process.listeners("unhandledRejection");
  process.removeAllListeners("unhandledRejection").once("unhandledRejection", unhandled);
  const blocked = await opened("America/New_York", KEY, () => Promise.reject(new TypeError("Failed to fetch")));
  await settled();
  for (const other of others) process.on("unhandledRejection", other);
  assert.deepEqual([blocked.link.href, blocked.started.length, asked.includes(run)], [NOW, 0, true]);
  assert.equal(unhandled.mock.callCount(), 1, "PostHog was asked for, and did not come");
});

test("has PostHog keep nothing for a visitor who may not be joined, and says nothing of them on the links", async () => {
  const { link, started } = await opened("Europe/Berlin", KEY, (posthog) => posthog);
  await settled();
  assert.equal(link.href, `${SIGN_IN}?utm_source=x`);
  assert.deepEqual(
    started.map((options) => [options.persistence, options.advanced_disable_feature_flags]),
    [["memory", true]],
    "PostHog keeps no id, and asks for no flag, which it would put on every event",
  );
});

test("re-words the page by a flag for a visitor who may be joined, and reads the flag, which counts them", async () => {
  const { headline, read } = await opened("America/New_York", KEY, (posthog) => posthog);
  await settled();
  assert.deepEqual([headline.textContent, read], ["From the flag", ["headline"]]);
});

test("shows a visitor who may not be joined the words the page was built with, and reads no flag", async () => {
  const { headline, read, started } = await opened("Europe/Berlin", KEY, (posthog) => posthog);
  await settled();
  assert.equal(started.length, 1, "PostHog started");
  assert.deepEqual([headline.textContent, read], ["As built", []]);
});

test("re-words the page by the flags it is given itself, whoever the visitor is", async () => {
  for (const timeZone of ["America/New_York", "Europe/Berlin"]) {
    const { headline } = await opened(timeZone, "", () => undefined, { headline: { text: "Given" } });
    assert.equal(headline.textContent, "Given", timeZone);
  }
});

test("asks for PostHog only once the page has loaded and the browser is idle, and listens for errors until then", async () => {
  const idle = mock.fn((_: () => void) => undefined);
  moment = { readyState: "interactive", idle };
  const listening = mock.method(EventTarget.prototype, "addEventListener");
  const { started } = await opened("America/New_York", KEY, (posthog) => posthog);
  const kinds = listening.mock.calls.map((call) => call.arguments[0]);
  assert.deepEqual(kinds, ["error", "unhandledrejection", "load"]);
  assert.equal(idle.mock.callCount(), 0, "the page has not loaded");
  window.dispatchEvent(new Event("load"));
  assert.deepEqual([idle.mock.callCount(), asked.includes(run)], [1, false], "the browser is not idle");
  idle.mock.calls[0]?.arguments[0]();
  await settled();
  assert.deepEqual([asked.includes(run), started.length], [true, 1]);
});

test("listens for no error where there is no key", async () => {
  const listening = mock.method(EventTarget.prototype, "addEventListener");
  await opened("America/New_York", "", () => undefined);
  assert.equal(listening.mock.callCount(), 0);
});

test("keeps a joined visitor's id in a cookie on the root domain, so the dashboard reads the same visitor", async () => {
  const { started, registered } = await opened("America/New_York", KEY, (posthog) => posthog);
  await settled();
  assert.equal(started[0]?.cross_subdomain_cookie, true);
  assert.deepEqual(registered, [
    {
      product: "weft",
      source: "weft-frontend",
      surface: "site",
      app: "weft",
      environment: "production",
      release: "0.0.0+test",
    },
  ]);
});

test("calls the docs name its own surface, in the same tags", async () => {
  const { registered } = await opened(
    "America/New_York",
    KEY,
    (posthog) => posthog,
    undefined,
    "https://docs.weft.sh/guide",
  );
  await settled();
  assert.equal(registered[0]?.surface, "docs");
  assert.equal(registered[0]?.environment, "production");
});

test("keeps no cross-subdomain cookie for a visitor who may not be joined", async () => {
  const { started } = await opened("Europe/London", KEY, (posthog) => posthog);
  await settled();
  assert.ok(!("cross_subdomain_cookie" in (started[0] ?? {})), "no root-domain cookie is written");
  assert.equal(started[0]?.persistence, "memory");
});
