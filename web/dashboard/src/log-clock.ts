// Apart from when.ts, which every page loads: only what shows a log needs it (decision 0042).

/** The time of day, to the second, for a log line: "14:03:07". `timeZone` is the browser's unless given. */
export function clock(millis: number, timeZone?: string): string {
  return new Date(millis).toLocaleTimeString("en-GB", { hour12: false, timeZone });
}
