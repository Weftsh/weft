// Where a visitor came from is the site they came from, never the page of it: a page's address may say what they were
// reading, searched for or were sent alone, which is not weft.sh's to know (decision 0028). A browser says the site
// alone by itself, unless that site asks it to say more.

/** The site `address` is on, as a browser says it: `https://x.com/`. None of what is no address. */
export function siteOf(address: string): string {
  // Read here rather than by `URL`, whose word for an app's address (`android-app://`) is not every browser's.
  const site = /^[a-z][a-z\d+.-]*:\/\/[^/?#]+/i.exec(address)?.[0];
  return site ? `${site}/` : "";
}

/**
 * The site a visitor from elsewhere came to `host` from; "" for one who came from no other. From then on `page` says no
 * more than that itself, to whatever reads it: PostHog's script does, for its events and its flags.
 */
export function cameFrom(page: { readonly referrer: string }, host: string): string {
  const site = siteOf(page.referrer);
  if (!site || site.endsWith(`://${host}/`)) return "";
  Object.defineProperty(page, "referrer", { configurable: true, value: site });
  return site;
}
