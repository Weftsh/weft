// Times as a person reads them. The API gives every time in milliseconds since the Unix epoch, as `Date.now()`.

const UNITS: readonly [number, Intl.RelativeTimeFormatUnit][] = [
  [60, "second"],
  [60, "minute"],
  [24, "hour"],
  [30, "day"],
  [12, "month"],
  [Number.POSITIVE_INFINITY, "year"],
];

const format = new Intl.RelativeTimeFormat("en", { numeric: "auto" });

/** How long ago `millis` was, as of `now`: "just now", "5 minutes ago", "yesterday". */
export function ago(millis: number, now = Date.now()): string {
  let amount = Math.round((millis - now) / 1000);
  // Intl says "now", which does not read after a verb ("set now"); a server's clock may be a little ahead.
  if (Math.abs(amount) < 5) return "just now";
  for (const [size, unit] of UNITS) {
    if (Math.abs(amount) < size) return format.format(amount, unit);
    amount = Math.round(amount / size);
  }
  return format.format(amount, "year");
}

/** The full date and time, for a `title` beside `ago`. */
export function at(millis: number): string {
  return new Date(millis).toLocaleString("en", { dateStyle: "medium", timeStyle: "short" });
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
