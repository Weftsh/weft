// The funnel's first steps (PRD: visit → CTA click → GitHub sign-in → server connected → first live URL).
//
// - Every element marked `data-cta` sends `cta_click` with its id, label, page and position.
// - A visitor's first UTM parameters and the site they came from are kept for the session and carried on every link to
//   sign-in, so sign-up knows where they came from.
// - PostHog feature flags with a `{"text": ...}` payload re-word what is tagged `data-experiment`.
//
// Events always land in `window.weftEvents` too, which tests read; PostHog loads only when a key was set at
// build time, after the page has loaded, so it never slows the first paint.

import { CTA_EVENT } from "../content";
import { POSTHOG_HOST, POSTHOG_KEY } from "../config";
import { cameFrom } from "./came-from";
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

const UTM = ["utm_source", "utm_medium", "utm_campaign", "utm_term", "utm_content"];
const FIRST_TOUCH = "weft:first-touch";
/** Cookie that keeps a referral code through signup and checkout (decision 0198). */
const REF_COOKIE = "weft_ref";
/** A personal referral code: 8–12 lowercase letters and digits (decision 0198). */
const REF_CODE = /^[a-z0-9]{8,12}$/;
/** A baked `PUBLIC_POSTHOG_KEY` must be a single `phc_` token; refuse shell noise or whitespace. */
const POSTHOG_KEY_SHAPE = /^phc_[A-Za-z0-9]{40,}$/;

const events = (window.weftEvents ??= []);
let analytics: PostHogLike | undefined;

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

/** A referral code from the URL, cookie, or stored first-touch (never the site a visitor came from). */
function referralCode(here: URLSearchParams, stored: Properties): string | undefined {
  const fromUrl = here.get("ref");
  if (fromUrl && isReferralCode(fromUrl)) return fromUrl;
  const fromCookie = readCookie(REF_COOKIE);
  if (fromCookie && isReferralCode(fromCookie)) return fromCookie;
  if (stored.ref && isReferralCode(stored.ref)) return stored.ref;
  return undefined;
}

/** The first UTM parameters and other site a visitor came from this session; a later visit's own UTM wins.
 *  A referral code in `?ref=` (decision 0198) wins over the site they came from and is kept in `weft_ref`. */
function firstTouch(): Properties {
  const here = new URLSearchParams(location.search);
  const fresh: Properties = {};
  for (const key of UTM) {
    const value = here.get(key);
    if (value) fresh[key] = value;
  }
  let stored: Properties;
  try {
    stored = JSON.parse(sessionStorage.getItem(FIRST_TOUCH) ?? "{}") as Properties;
  } catch {
    stored = {};
  }
  const code = referralCode(here, stored);
  const outside = cameFrom(document, location.host);
  let touch: Properties;
  if (Object.keys(fresh).length === 0 && Object.keys(stored).length > 0 && !code) {
    touch = { ...stored };
  } else {
    touch = { ...stored, ...fresh };
    if (code) {
      touch.ref = code;
      writeCookie(REF_COOKIE, code);
    } else if (outside) {
      touch.ref = outside;
    } else if (stored.ref) {
      touch.ref = stored.ref;
    }
  }
  if (code) {
    touch.ref = code;
    writeCookie(REF_COOKIE, code);
  }
  try {
    sessionStorage.setItem(FIRST_TOUCH, JSON.stringify(touch));
  } catch {
    // Storage blocked: the links still carry what this page knows.
  }
  return touch;
}

/** Adds where the visitor came from to every link to sign-in. */
function carry(touch: Properties): void {
  for (const link of document.querySelectorAll<HTMLAnchorElement>("a[data-signup]")) {
    const url = new URL(link.href, location.href);
    for (const [key, value] of Object.entries(touch)) url.searchParams.set(key, value);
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

async function loadPostHog(): Promise<void> {
  if (!usablePosthogKey(POSTHOG_KEY)) return;
  const { default: posthog } = await import("posthog-js");
  posthog.init(POSTHOG_KEY, {
    api_host: POSTHOG_HOST,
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
  // Every event from the site says where it came from, so its errors are told from other products' in one project.
  posthog.register({ product: "weft", source: "weft-frontend", surface: "site", app: "weft" });
  analytics = posthog;
  for (const { event, properties } of events) posthog.capture(event, properties);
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

carry(firstTouch());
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
