// Signing a browser in and out (decision 0042). These are the control plane's own pages, not operations of the
// contract: a person does them in a browser, and the CLI has `weft login` instead.

/** Where a browser goes to sign in with GitHub; it comes back to `next`, a path on this control plane. */
export function signInUrl(next = "/"): string {
  const back = next.startsWith("/") && !next.startsWith("//") ? next : "/";
  return `/v1/auth/github?next=${encodeURIComponent(back)}`;
}

/** Where a sign-out form posts. The API checks that it came from this control plane's own page (`Origin`). */
export const SIGN_OUT_URL = "/v1/auth/sign-out";
