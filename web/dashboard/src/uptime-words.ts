// Whether production answers, beside its address in the project's header (decision 0055): a word and a tone,
// never a colour alone, and what the last day's checks found when pointed at.

import type { UptimeView } from "@weft/sdk";

export interface Standing {
  readonly tone: "good" | "bad";
  readonly text: string;
  /** What pointing at it says. */
  readonly title: string;
}

/** Nothing before the first check, or while there is no production to check. */
export function standing(view: UptimeView, time: (at: number) => string): Standing | undefined {
  if (!view.status || view.since === undefined) return undefined;
  const day = `${view.answered} of ${view.checked} checks in the last 24 hours found it up`;
  if (view.status === "up") return { tone: "good", text: "Up", title: `Production answers: ${day}.` };
  const reason = view.outages.at(-1)?.reason;
  const found = reason ? `checks find ${reason}` : "checks find no answer";
  return { tone: "bad", text: `Down since ${time(view.since)}`, title: `Production is down: ${found}. ${day}.` };
}
