// Whether production answers, beside its address in the project's header (decision 0055): a word and a tone,
// never a colour alone, and what the last day's checks found when pointed at. Down says how long it has been down,
// which reads the same in every time zone, and keeps since when, in the reader's own time zone, and why the checks
// failed in a detail anyone can open, by tap as well as by pointing: a phone has no hover.

import type { UptimeView } from "@weft/sdk";

export interface Standing {
  readonly tone: "good" | "bad";
  readonly text: string;
  /** What pointing at it says. */
  readonly title: string;
  /** When down: since when, in the reader's time zone, and why the checks failed; opened from the badge. */
  readonly detail?: string;
}

const MINUTE = 60_000;

/** How long `since` was before `now`, short: "under a minute", "5m", "3h", "2d". */
export function duration(since: number, now: number): string {
  const minutes = Math.floor(Math.max(0, now - since) / MINUTE);
  if (minutes < 1) return "under a minute";
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h`;
  return `${Math.floor(hours / 24)}d`;
}

/** The time of day and the reader's time zone, with the date when it was not `now`'s day: "16:55 EST". */
export function localTime(at: number, now: number, timeZone?: string): string {
  const zone = timeZone ?? Intl.DateTimeFormat().resolvedOptions().timeZone;
  const day = (millis: number) => new Date(millis).toLocaleDateString("en-CA", { timeZone: zone });
  const time = new Date(at).toLocaleTimeString("en-GB", {
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
    timeZone: zone,
    timeZoneName: "short",
  });
  if (day(at) === day(now)) return time;
  const date = new Date(at).toLocaleDateString("en-GB", { day: "numeric", month: "short", timeZone: zone });
  return `${date}, ${time}`;
}

/** Nothing before the first check, or while there is no production to check. */
export function standing(view: UptimeView, now: number = Date.now()): Standing | undefined {
  if (!view.status || view.since === undefined) return undefined;
  const day = `${view.answered} of ${view.checked} checks in the last 24 hours found it up`;
  if (view.status === "up") return { tone: "good", text: "Up", title: `Production answers: ${day}.` };
  const reason = view.outages.at(-1)?.reason;
  const found = reason ? `checks find ${reason}` : "checks find no answer";
  const lasted = duration(view.since, now);
  const detail = `Production is down: ${found}, since ${localTime(view.since, now)}. ${day}.`;
  return {
    tone: "bad",
    text: lasted === "under a minute" ? "Down for under a minute" : `Down for ${lasted}`,
    title: detail,
    detail,
  };
}
