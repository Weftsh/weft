// Where the sign-in screen says what is kept about whoever signs in: at the hosted Weft alone. A Weft that somebody
// runs themselves sends us nothing, so our page would say what is not so of theirs.

const HOSTED = "app.weft.sh";
const PAGE = "https://weft.sh/privacy";

/** The privacy page of the Weft at `host`, when that is the hosted one. */
export function privacyPage(host: string): string | undefined {
  return host === HOSTED ? PAGE : undefined;
}

/** The one for the address this browser is at. */
export function privacyPageHere(): string | undefined {
  return typeof window === "undefined" ? undefined : privacyPage(window.location.host);
}
