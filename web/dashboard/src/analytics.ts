// Product analytics in the dashboard (issue 2573): pageviews from app.weft.sh at last, tagged as the site's
// are, and the visitor the site knew joined to the team they sign in as. Nothing is sent without a key baked
// in at build time. Nobody who may not be joined is (decision 0028): their pageviews are counted under an id
// the browser keeps only in memory, and they are never identified.

import type { WhoAmI } from "@weft/sdk";

/** A baked PostHog key must be a single `phc_` token, as the site holds its own: refuse shell noise. */
const KEY_SHAPE = /^phc_[A-Za-z0-9]{40,}$/;

/** What the build baked in: the project key and host, and the release the dashboard was built from. */
export interface AnalyticsSettings {
  readonly key: string;
  readonly host: string;
  readonly release: string;
}

/** The settings in `env` (the build's `PUBLIC_*`, mapped in `next.config.mjs`), or nothing where the key is
 *  absent or not a key: a dashboard built without one sends nothing anywhere. */
export function settingsOf(env: {
  PUBLIC_POSTHOG_KEY?: string;
  PUBLIC_POSTHOG_HOST?: string;
  PUBLIC_RELEASE?: string;
}): AnalyticsSettings | undefined {
  const key = env.PUBLIC_POSTHOG_KEY ?? "";
  if (!KEY_SHAPE.test(key)) return undefined;
  return {
    key,
    host: env.PUBLIC_POSTHOG_HOST || "https://us.i.posthog.com",
    release: env.PUBLIC_RELEASE || "development",
  };
}

/** Which environment a page on `hostname` is in (issue 2573), in the site's words: the hosted names are
 *  production, a developer's own machine is development, and any other name (a preview's) is a preview. */
export function environmentOf(hostname: string): string {
  if (hostname === "weft.sh" || hostname === "docs.weft.sh" || hostname === "app.weft.sh") return "production";
  if (hostname === "localhost" || hostname === "127.0.0.1" || hostname === "[::1]") return "development";
  return "preview";
}

/** Zones of the countries that are not under `Europe/`, as the site's own list has them (decision 0028). */
const UNJOINED = new Set([
  "Atlantic/Canary",
  "Atlantic/Azores",
  "Atlantic/Madeira",
  "Atlantic/Reykjavik",
  "Atlantic/Jan_Mayen",
  "Arctic/Longyearbyen",
  "Africa/Ceuta",
  "Asia/Nicosia",
  "Asia/Famagusta",
  "America/Guadeloupe",
  "America/Martinique",
  "America/Cayenne",
  "America/Marigot",
  "America/St_Barthelemy",
  "America/Miquelon",
  "Indian/Reunion",
  "Indian/Mayotte",
]);

/** Whether a visitor's visits may be joined to their sign-in (decision 0028): not in the EU, the EEA, the UK
 *  or Switzerland. The browser's time zone says where they are, so nobody's address is asked. In doubt the
 *  answer is no. The site's rule, word for word. */
export function mayBeJoined(zone?: string): boolean {
  let here = zone;
  if (here === undefined) {
    try {
      here = Intl.DateTimeFormat().resolvedOptions().timeZone;
    } catch {
      // A browser that cannot say where it is.
    }
  }
  return !!here?.includes("/") && !/^(Europe|Etc)\//.test(here) && !UNJOINED.has(here);
}

/** How PostHog is started. A visitor who may be joined keeps their id in a cookie on the root domain, so the
 *  site and the dashboard read the same visitor (issue 2573); one who may not is somebody new on every page. */
export interface StartOptions {
  api_host: string;
  cross_subdomain_cookie?: boolean;
  persistence?: "memory";
  advanced_disable_feature_flags?: boolean;
  capture_pageview: boolean;
  person_profiles: "identified_only";
}

export function startOptions(settings: AnalyticsSettings, joined: boolean): StartOptions {
  return {
    api_host: settings.host,
    ...(joined ? { cross_subdomain_cookie: true } : { persistence: "memory" as const, advanced_disable_feature_flags: true }),
    // Pageviews are captured as pages open, the first and every route change after it.
    capture_pageview: true,
    person_profiles: "identified_only",
  };
}

/** What every event from the dashboard says of itself (issue 2573), in the site's tags: which product, which
 *  surface, which environment, which release. */
export function tagsOf(hostname: string, release: string): Record<string, string> {
  return {
    product: "weft",
    source: "weft-frontend",
    surface: "dashboard",
    app: "weft",
    environment: environmentOf(hostname),
    release,
  };
}

/** The part of PostHog the dashboard calls. */
export interface PostHogLike {
  init(key: string, options: StartOptions): void;
  register(properties: Record<string, string>): void;
  identify(id: string): void;
}

/** Joins the visitor to their team: `identify` with the team's analytics id, which `auth.whoami` hands over
 *  (it is made of a number alone and names nobody, decision 0028). Once per id, and never for a visitor who
 *  may not be joined or a session that has not said whose it is. Says whether it identified. */
export function identifyOnce(
  posthog: PostHogLike,
  me: WhoAmI | undefined,
  joined: boolean,
  already: Set<string>,
): boolean {
  const id = me?.analytics_id;
  if (!id || !joined || already.has(id)) return false;
  already.add(id);
  posthog.identify(id);
  return true;
}

let loaded: Promise<PostHogLike | undefined> | undefined;
const identified = new Set<string>();

/** Starts analytics in the browser, once: loads PostHog, starts it, and tags every event. Without a baked
 *  key, nothing is loaded and nothing is sent. The values are read one by one: the bundler bakes each
 *  `process.env.X` in where it stands, and would leave the whole object behind empty. */
export function bootAnalytics(): Promise<void> {
  loaded ??= (async () => {
    const settings = settingsOf({
      PUBLIC_POSTHOG_KEY: process.env.PUBLIC_POSTHOG_KEY,
      PUBLIC_POSTHOG_HOST: process.env.PUBLIC_POSTHOG_HOST,
      PUBLIC_RELEASE: process.env.PUBLIC_RELEASE,
    });
    if (!settings) return undefined;
    const { default: posthog } = await import("posthog-js");
    const like = posthog as unknown as PostHogLike;
    like.init(settings.key, startOptions(settings, mayBeJoined()));
    like.register(tagsOf(location.hostname, settings.release));
    return like;
  })();
  return loaded.then(() => undefined);
}

/** Identifies the signed-in member's team to analytics, once it is known and once per team. */
export async function identifyFrom(me: WhoAmI | undefined): Promise<void> {
  if (!me?.analytics_id || !mayBeJoined()) return;
  await bootAnalytics();
  const posthog = await loaded;
  if (posthog) identifyOnce(posthog, me, true, identified);
}
