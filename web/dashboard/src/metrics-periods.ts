// The periods the metrics tab looks back over, and what it reads for each: apart from the words that draw them,
// so the page that preloads a tab's read carries only this (decision 0042, "Fast by construction").

/** The periods a member can look back over, each with how many minutes one bar holds, so no chart has more than
 * 96 bars however wide the screen. */
export const PERIODS = [
  { hours: 1, label: "1 hour", phrase: "the last hour", perBar: 1 },
  { hours: 6, label: "6 hours", phrase: "the last 6 hours", perBar: 5 },
  { hours: 24, label: "24 hours", phrase: "the last 24 hours", perBar: 15 },
] as const;

export type Period = (typeof PERIODS)[number];

/** The period `hours` names, or the first. */
export function periodOf(hours: string | null): Period {
  return PERIODS.find((w) => String(w.hours) === hours) ?? PERIODS[0];
}

/** What the tab reads for a period: every minute of it, the one in progress included. */
export function metricsRead(name: string, hours: string | null): { name: string; minutes: string } {
  return { name, minutes: String(periodOf(hours).hours * 60) };
}
