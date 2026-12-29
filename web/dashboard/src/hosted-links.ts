// What the sign-in screen links of our own pages, the terms and what is kept about whoever signs in: at the hosted Weft
// alone. A Weft that somebody runs themselves sends us nothing, and our terms do not cover it, so our pages would say
// what is not so of theirs.

const HOSTED = "app.weft.sh";
const PAGES = { privacy: "https://weft.sh/privacy", terms: "https://weft.sh/terms" } as const;

/** Our pages for whoever signs in to the Weft at `host`, when that is the hosted one. */
export function hostedLinks(host: string): typeof PAGES | undefined {
  return host === HOSTED ? PAGES : undefined;
}

/** Those for the address this browser is at. */
export function hostedLinksHere(): typeof PAGES | undefined {
  return typeof window === "undefined" ? undefined : hostedLinks(window.location.host);
}
