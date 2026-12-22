// What PostHog is told of any address in an event: the page, and how the visitor came to it. The rest of a query and
// the whole fragment may be what a visitor typed into a tool, which weft.sh says it never sends (decision 0211).
//
// posthog-js puts addresses in more places than an event's own (`$current_url`, first-touch properties, the elements
// of a click, a heat map's keys, an error's words) and adds to them with each release, so every string is read.

const ADDRESS = /https?:\/\/[^\s"'<>\\]+/gi;
const CAMPAIGN = /^utm_[a-z]+$/;
/** A `ref` that is a word (a referral code, a campaign), not the address of another page with a query of its own. */
const WORD = /^[\w.-]+$/;

function reported(address: string): string {
  const [whole = ""] = address.split("#");
  const at = whole.indexOf("?");
  if (at < 0) return whole;
  const kept = [...new URLSearchParams(whole.slice(at + 1))].filter(
    ([key, value]) => CAMPAIGN.test(key) || (key === "ref" && WORD.test(value)),
  );
  const query = new URLSearchParams(kept).toString();
  return whole.slice(0, at) + (query && `?${query}`);
}

/** `value` with every address in it cut to what is reported, whatever holds it. */
export function withReportedAddresses<T>(value: T): T {
  return cut(value) as T;
}

function cut(value: unknown): unknown {
  if (typeof value === "string") return value.replace(ADDRESS, reported);
  if (Array.isArray(value)) return value.map(cut);
  if (value === null || typeof value !== "object" || Object.getPrototypeOf(value) !== Object.prototype) return value;
  return Object.fromEntries(Object.entries(value).map(([key, held]) => [cut(key), cut(held)]));
}
