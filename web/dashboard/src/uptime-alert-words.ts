// How a project's own uptime mail settings stand, in the words of its Settings tab (decision 0197): the project's
// override, or the team's value for what it leaves to the team, which `alerts.settings.get` answers. Until that has
// answered, or when it is refused, such a line says only that the team decides.

import type { AlertSettingsView } from "@weft/sdk";

const FOLLOWS = "Team default.";
const AS_THE_TEAM = "as the team has it.";

/** "5 minutes", "1 minute", "90 seconds". */
function duration(seconds: number): string {
  const [count, unit] = seconds % 60 === 0 ? [seconds / 60, "minute"] : [seconds, "second"];
  return `${count} ${unit}${count === 1 ? "" : "s"}`;
}

const pauses = (on: boolean) => (on ? "On: deploys pause uptime mail" : "Off: deploys do not pause uptime mail");

/** The "Downtime delay" line: "15 minutes (override)." or "5 minutes, as the team has it." */
export function delayState(own: number | undefined, team: AlertSettingsView | undefined): string {
  if (own !== undefined) return `${duration(own)} (override).`;
  return team ? `${duration(team.downtime_alert_delay_seconds)}, ${AS_THE_TEAM}` : FOLLOWS;
}

/** The "Pause during deploys" line, whose own value needs no mark: it says what happens. */
export function pauseState(own: boolean | undefined, team: AlertSettingsView | undefined): string {
  if (own !== undefined) return `${pauses(own)}.`;
  return team ? `${pauses(team.pause_alerts_during_deploy)}, ${AS_THE_TEAM}` : FOLLOWS;
}
