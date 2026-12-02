// What the site needs to know at build time, from `PUBLIC_*` environment variables (Astro bakes them into
// the static pages). Nothing here is a secret: a PostHog project key is meant to be public.

const env = import.meta.env;

/** Where "Deploy with GitHub" goes: the dashboard's GitHub sign-in. */
export const SIGN_IN_URL: string = env.PUBLIC_SIGN_IN_URL || "/sign-in";

/** PostHog project key; without one, nothing is sent anywhere (events stay in `window.weftEvents`). */
export const POSTHOG_KEY: string = env.PUBLIC_POSTHOG_KEY || "";

export const POSTHOG_HOST: string = env.PUBLIC_POSTHOG_HOST || "https://us.i.posthog.com";
