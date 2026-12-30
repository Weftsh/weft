// Signing a browser in and out (decision 0042). These are the control plane's own pages, not operations of the
// contract: a person does them in a browser, and the CLI has `weft login` instead.

/**
 * A path a browser cannot read as another site's, as `weft_domain::LocalPath`: it reads a backslash as a slash, and
 * drops tabs and line breaks before it reads a URL at all. In the query a backslash is only that.
 */
const LOCAL_PATH = /^\/(?!\/)[\x21-\x3e\x40-\x5b\x5d-\x7e]*(\?[\x21-\x7e]*)?$/;

/** Where a browser goes to sign in with GitHub; it comes back to `next`, a path on this control plane. `source`: what
 * led there, by which such sign-ins are counted (decision 0028). */
export function signInUrl(next = "/", source?: "demo"): string {
  const back = LOCAL_PATH.test(next) ? next : "/";
  return `/v1/auth/github?next=${encodeURIComponent(back)}${source ? `&utm_source=${source}` : ""}`;
}

/** Where somebody signed out goes to look around the demo, where there is one (decision 2439). */
export const DEMO_URL = "/v1/auth/demo";

/** The page where someone asked onto a team says yes, or starts one of their own. */
export const JOIN_URL = "/v1/auth/join";

/** Where a sign-out form posts. The API checks that it came from this control plane's own page (`Origin`). */
export const SIGN_OUT_URL = "/v1/auth/sign-out";

/** Where the form that adds a member posts: the browser goes on to GitHub, which confirms who asks (decision 0042). */
export const ADD_MEMBER_URL = "/v1/auth/members";
