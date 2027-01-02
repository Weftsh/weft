// The funnel's first steps (PRD: visit → CTA click → GitHub sign-in → server connected → first live URL).
//
// - Every element marked `data-cta` sends `cta_click` with its id, label, page and position.
// - A visitor's first UTM parameters and referrer are kept for 90 days and carried on every link to sign-in, so
//   sign-up knows where they came from; once PostHog has loaded, so is its id for them, which joins their visits to
//   the sign-in. Not for visitors from the EU, the EEA, the UK or Switzerland: nothing of theirs is kept or joined
//   (decision 0028).
// - PostHog feature flags with a `{"text": ...}` payload re-word what is tagged `data-experiment`, for visitors who may
//   be joined.
//
// Events always land in `window.weftEvents` too, which tests read; PostHog loads only when a key was set at
// build time, after the page has loaded, so it never slows the first paint.

import { CTA_EVENT } from "../content";
import { POSTHOG_HOST, POSTHOG_KEY, RELEASE } from "../config";
import { keepErrors } from "./early-errors";
import { campaign, firstTouch, forget, type Source } from "./first-touch";
import { mayBeJoined } from "./joined-zones";
import { withReportedAddresses } from "./reported-addresses";

type Properties = Record<string, string>;

interface Flags {
  payload(flag: string): unknown;
}

interface PostHogLike {
  capture(event: string, properties?: Properties): void;
}

declare global {
  interface Window {
    weftEvents?: { event: string; properties: Properties }[];
    /** Flag payloads to apply before PostHog answers: what tests use to see a variant. */
    __WEFT_FLAGS__?: Record<string, unknown>;
  }
}

/** Cookie that keeps a referral code through signup and checkout (decision 0198). */
const REF_COOKIE = "weft_ref";
/** A personal referral code: 8–12 lowercase letters and digits (decision 0198). */
const REF_CODE = /^[a-z0-9]{8,12}$/;
/** A baked `PUBLIC_POSTHOG_KEY` must be a single `phc_` token; refuse shell noise or whitespace. */
const POSTHOG_KEY_SHAPE = /^phc_[A-Za-z0-9]{40,}$/;

const joined = mayBeJoined();
const events = (window.weftEvents ??= []);
let analytics: PostHogLike | undefined;
/** Has PostHog told of the errors that came before it. Without a key none are kept: nobody is ever told. */
const tellEarlyErrors = usablePosthogKey(POSTHOG_KEY) ? keepErrors() : undefined;

function usablePosthogKey(key: string): boolean {
  return POSTHOG_KEY_SHAPE.test(key);
}

function isReferralCode(value: string): boolean {
  return REF_CODE.test(value);
}

function readCookie(name: string): string | undefined {
  const prefix = `${name}=`;
  for (const part of document.cookie.split(";")) {
    const trimmed = part.trim();
    if (trimmed.startsWith(prefix)) {
      try {
        return decodeURIComponent(trimmed.slice(prefix.length));
      } catch {
        return trimmed.slice(prefix.length);
      }
    }
  }
  return undefined;
}

function writeCookie(name: string, value: string): void {
  document.cookie = `${name}=${encodeURIComponent(value)};path=/;max-age=${60 * 60 * 24 * 90};samesite=lax`;
}

function track(event: string, properties: Properties): void {
  events.push({ event, properties });
  analytics?.capture(event, properties);
}

/** A referral code from the URL or the cookie, which it is kept in (never an HTTP referrer URL). */
function referralCode(): string | undefined {
  const code = [new URLSearchParams(location.search).get("ref"), readCookie(REF_COOKIE)].find(
    (given) => given && isReferralCode(given),
  );
  if (code) writeCookie(REF_COOKIE, code);
  return code ?? undefined;
}

/** Where the visitor came from: what is kept of it, or for one who may not be joined only what this page's own address
 *  says. A referral code (decision 0198) wins over an HTTP referrer. */
function cameFrom(): Source {
  const code = referralCode();
  const outside = document.referrer && new URL(document.referrer).host !== location.host ? document.referrer : "";
  const source = joined
    ? firstTouch(location.search, outside, () => localStorage, Date.now())
    : campaign(location.search);
  return code ? { ...source, ref: code } : source;
}

/** Adds `carried` to every link to sign-in. */
function carry(carried: Properties): void {
  for (const link of document.querySelectorAll<HTMLAnchorElement>("a[data-signup]")) {
    const url = new URL(link.href, location.href);
    for (const [key, value] of Object.entries(carried)) url.searchParams.set(key, value);
    link.href = url.origin === location.origin ? url.pathname + url.search + url.hash : url.toString();
  }
}

/** Re-words what each flag's payload names. */
function applyFlags(flags: Flags): void {
  for (const element of document.querySelectorAll<HTMLElement>("[data-experiment]")) {
    const payload = flags.payload(element.dataset.experiment ?? "") as { text?: unknown } | undefined;
    if (typeof payload?.text !== "string") continue;
    const target = element.querySelector<HTMLElement>("[data-experiment-text]") ?? element;
    target.textContent = payload.text;
  }
}

function onClick(event: MouseEvent): void {
  const element = (event.target as Element | null)?.closest<HTMLElement>("[data-cta]");
  if (!element) return;
  track(CTA_EVENT, {
    cta: element.dataset.cta ?? "",
    label: (element.textContent ?? "").replace(/\s+/g, " ").trim(),
    page: location.pathname,
    position: element.dataset.position ?? "",
  });
}

/** Which surface of the site this is (issue 2573): the same build answers for the docs name too, and its
 *  pageviews are told from the marketing pages' by the name the visitor came to. */
function surfaceOf(hostname: string): string {
  return hostname === "docs.weft.sh" ? "docs" : "site";
}

/** Which environment a page on `hostname` is in (issue 2573): the hosted names are production, a developer's
 *  own machine is development, and any other name (a preview's) is a preview. */
function environmentOf(hostname: string): string {
  if (hostname === "weft.sh" || hostname === "docs.weft.sh" || hostname === "app.weft.sh") return "production";
  if (hostname === "localhost" || hostname === "127.0.0.1" || hostname === "[::1]") return "development";
  return "preview";
}

async function loadPostHog(): Promise<void> {
  if (!usablePosthogKey(POSTHOG_KEY)) return;
  const { default: posthog } = await import("posthog-js");
  posthog.init(POSTHOG_KEY, {
    api_host: POSTHOG_HOST,
    // Whoever may be joined keeps their id in a cookie on the root domain, so the dashboard on app.weft.sh
    // reads the same visitor and their visits join their sign-in (issue 2573). Whoever may not be joined is
    // somebody new on every page: PostHog keeps no id in their browser. It asks for no flags either, which it
    // would put on their every event as if they had seen the variant.
    ...(joined ? { cross_subdomain_cookie: true } : { persistence: "memory", advanced_disable_feature_flags: true }),
    capture_pageview: true,
    person_profiles: "identified_only",
    // Uncaught errors and unhandled rejections go to error tracking (PostHog's `$exception`).
    capture_exceptions: true,
    // What a visitor types into a tool is never sent (decision 0211). A page keeps it in its address's fragment alone,
    // which PostHog then leaves out of everything it sends, its requests for flags and recordings included;
    // `before_send` holds every event to it, whatever a page puts in its query. What a tool shows of it is marked
    // `ph-no-capture`, which keeps it out of a recording.
    disable_capture_url_hashes: true,
    before_send: withReportedAddresses,
    // A click says which button by its words; its attributes may hold an address (a link to sign-in carries one).
    mask_all_element_attributes: true,
  });
  // Every event from the site says where it came from, so its errors are told from other products' in one project,
  // and which surface, environment and release sent it (issue 2573).
  posthog.register({
    product: "weft",
    source: "weft-frontend",
    surface: surfaceOf(location.hostname),
    app: "weft",
    environment: environmentOf(location.hostname),
    release: RELEASE,
  });
  // It listens for errors itself since `init`, in this same step.
  tellEarlyErrors?.();
  analytics = posthog;
  if (joined) carry({ visitor: posthog.get_distinct_id() });
  for (const { event, properties } of events) posthog.capture(event, properties);
  // Somebody new on every page would see other words from one to the next, and count as one more person each time.
  if (!joined) return;
  posthog.onFeatureFlags(() => {
    applyFlags({
      payload: (flag) => {
        // Reading the flag records the exposure for the experiment.
        posthog.getFeatureFlag(flag);
        return posthog.getFeatureFlagPayload(flag);
      },
    });
  });
}

if (!joined) forget([() => localStorage, () => sessionStorage], document, location.hostname);
carry(cameFrom());
document.addEventListener("click", onClick);
if (window.__WEFT_FLAGS__) {
  const given = window.__WEFT_FLAGS__;
  applyFlags({ payload: (flag) => given[flag] });
}
if (usablePosthogKey(POSTHOG_KEY)) {
  const later = () => {
    const idle = window.requestIdleCallback ?? ((run: () => void) => setTimeout(run, 1));
    idle(() => void loadPostHog());
  };
  if (document.readyState === "complete") later();
  else window.addEventListener("load", later, { once: true });
}
