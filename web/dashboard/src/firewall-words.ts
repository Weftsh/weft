// The Access tab's firewall rows in words (decision 0056): which addresses reach a project, and how often each may
// ask. The CLI's `weft firewall show` says the same things line by line.

import type { IpRule, RateLimit } from "@weft/sdk";

/** One or two ranges by name, more by how many. */
function ranges(list: readonly string[]): string {
  return list.length <= 2 ? list.join(" and ") : `${list.length} ranges`;
}

/** Which addresses the rules let in: a block wins, and once any range is let in, only those are. */
export function addresses(rules: readonly IpRule[]): string {
  const blocked = rules.filter((rule) => rule.action === "block").map((rule) => rule.range);
  const allowed = rules.filter((rule) => rule.action === "allow").map((rule) => rule.range);
  if (allowed.length === 0) {
    return blocked.length === 0 ? "Every address is let in." : `Every address but ${ranges(blocked)}.`;
  }
  return `Only ${ranges(allowed)}${blocked.length ? `, less ${ranges(blocked)}` : ""}.`;
}

const WINDOWS: Readonly<Record<number, string>> = { 1: "a second", 60: "a minute", 3600: "an hour", 86400: "a day" };

/** "100 requests a minute", "1 request every 90 seconds". */
export function perWindow(limit: RateLimit): string {
  const requests = limit.requests === 1 ? "1 request" : `${limit.requests.toLocaleString("en-US")} requests`;
  return `${requests} ${WINDOWS[limit.per_seconds] ?? `every ${limit.per_seconds.toLocaleString("en-US")} seconds`}`;
}

export function rateLimit(limit: RateLimit | undefined): string {
  return limit
    ? `Each address may send ${perWindow(limit)}.`
    : "Off: an address may send as many requests as it likes.";
}

/** Whether Cloudflare is in front of the project's custom domains (decision 0102), as the Access tab's row says it. */
export function cloudflare(on: boolean): string {
  return on
    ? "In front of its custom domains: they answer Cloudflare alone, and Cloudflare is believed about who each visitor is."
    : "Off: its custom domains answer every address.";
}

/** What the Domains tab says while a domain resolves to Cloudflare and Cloudflare is not in front yet. */
export const cloudflareNotInFront = (project: string): string =>
  `Cloudflare is not in front of ${project} yet: its custom domains still answer every address, so Cloudflare's firewall and cache can be gone around.`;
