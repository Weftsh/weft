// The funnel's first steps (PRD: visit → CTA click → GitHub sign-in → server connected → first live URL).
//
// - Every element marked `data-cta` sends `cta_click` with its id, label, page and position.
// - A visitor's first UTM parameters and referrer are kept for the session and carried on every link to
//   sign-in, so sign-up knows where they came from.
// - PostHog feature flags with a `{"text": ...}` payload re-word what is tagged `data-experiment`.
//
// Events always land in `window.weftEvents` too, which tests read; PostHog loads only when a key was set at
// build time, after the page has loaded, so it never slows the first paint.

import { CTA_EVENT } from "../content";
import { POSTHOG_HOST, POSTHOG_KEY } from "../config";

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
/** A baked `PUBLIC_POSTHOG_KEY` must be a single `phc_` token; refuse shell noise or whitespace. */
const POSTHOG_KEY_SHAPE = /^phc_[A-Za-z0-9]{40,}$/;

const events = (window.weftEvents ??= []);
let analytics: PostHogLike | undefined;

function usablePosthogKey(key: string): boolean {
  return POSTHOG_KEY_SHAPE.test(key);
}

function track(event: string, properties: Properties): void {
  events.push({ event, properties });
  analytics?.capture(event, properties);
}

/** The first UTM parameters and outside referrer seen this session; a later visit's own UTM wins. */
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
  const outside = document.referrer && new URL(document.referrer).host !== location.host;
  if (Object.keys(fresh).length === 0 && Object.keys(stored).length > 0) return stored;
  const touch: Properties = { ...fresh };
  if (outside) touch.ref = document.referrer;
  else if (stored.ref) touch.ref = stored.ref;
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
