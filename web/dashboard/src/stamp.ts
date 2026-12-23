// A time with its day, for what may be from before today. Apart from `when.ts`, which every page loads (decision 0042).

import { minuteOf } from "./when.ts";

/** The day `millis` falls on, "Mon 3 Dec", in the browser's time zone unless given. */
export function dayOf(millis: number, timeZone?: string): string {
  return new Date(millis).toLocaleDateString("en-GB", { weekday: "short", day: "numeric", month: "short", timeZone });
}

/** When something happened, to the minute: "14:05" today, "Sun 6 Dec 23:10" before. */
export function stamp(millis: number, now: number, timeZone?: string): string {
  const time = minuteOf(millis, timeZone);
  return dayOf(millis, timeZone) === dayOf(now, timeZone) ? time : `${dayOf(millis, timeZone)} ${time}`;
}
