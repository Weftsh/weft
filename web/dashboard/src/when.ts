// Times as a person reads them. The API gives every time in milliseconds since the Unix epoch, as `Date.now()`.

// What a page draws first is written here by hand, as `Intl` says it (`when.test.ts` holds the two together): the first
// use of `Intl` in a new tab takes 10 ms, before anything is on screen (decision 0042, "Fast by construction").

/** Each unit, how many of it make the next, and what one of it before and after now is called, where not "1 day ago". */
const UNITS: readonly [size: number, unit: string, before?: string, after?: string][] = [
  [60, "second"],
  [60, "minute"],
  [24, "hour"],
  [30, "day", "yesterday", "tomorrow"],
  [12, "month", "last month", "next month"],
  [Number.POSITIVE_INFINITY, "year", "last year", "next year"],
];

/** How long ago `millis` was, as of `now`: "just now", "5 minutes ago", "yesterday". */
export function ago(millis: number, now = Date.now()): string {
  let amount = Math.round((millis - now) / 1000);
  // Intl says "now", which does not read after a verb ("set now"); a server's clock may be a little ahead.
  if (Math.abs(amount) < 5) return "just now";
  for (const [size, unit, before, after] of UNITS) {
    const count = Math.abs(amount);
    if (count < size) {
      const named = count === 1 && (amount < 0 ? before : after);
      if (named) return named;
      const counted = `${count} ${unit}${count === 1 ? "" : "s"}`;
      return amount < 0 ? `${counted} ago` : `in ${counted}`;
    }
    amount = Math.round(amount / size);
  }
  return "some time ago";
}

/** The full date and time, for a `title` beside `ago`: "Dec 3, 2026, 2:05 PM". */
export function at(millis: number): string {
  const date = new Date(millis);
  const hours = date.getHours();
  // "Thu Dec 03 2026 14:05:00 GMT", in English everywhere.
  return String(date).replace(
    /^\w+ (\w+) 0?(\d+) (\d+) \d+:(\d+).*/,
    `$1 $2, $3, ${hours % 12 || 12}:$4 ${hours < 12 ? "AM" : "PM"}`,
  );
}

/** The day of a time to come, as it is said in a sentence: "29 December". `timeZone` is the browser's unless given. */
export function dayOf(millis: number, timeZone?: string): string {
  return new Date(millis).toLocaleDateString("en-GB", { day: "numeric", month: "long", timeZone });
}

/**
 * The time as a program reads it, for a `<time>`'s `dateTime`, or nothing for one no `Date` holds. Only here may
 * `toISOString` be called, which throws for such a time: a server says its lines' times, and one no `Date` held kept
 * the page from drawing (`cargo xtask check` holds it).
 */
export function iso(millis: number): string | undefined {
  const date = new Date(millis);
  return Number.isNaN(date.getTime()) ? undefined : date.toISOString();
}

/** The time of day, to the second, for a log line: "14:03:07". `timeZone` is the browser's unless given. */
export function clock(millis: number, timeZone?: string): string {
  return new Date(millis).toLocaleTimeString("en-GB", { hour12: false, timeZone });
}

/** The time of day to the minute, "14:05", in the browser's time zone unless given. */
export function minuteOf(millis: number, timeZone?: string): string {
  return new Date(millis).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit", hour12: false, timeZone });
}
