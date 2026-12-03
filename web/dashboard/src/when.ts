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
