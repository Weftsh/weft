// What the Settings tab says of a project's production key, `WEFT_TOKEN` (decision 0187), as `weft app-key show` and
// `weft app-key rotate` say it, apart from the page so a test can hold it: when it was last rotated and by whom, and
// whether production's app holds the key now in use; never the key itself, which only production's app is given.

import type { AppKey, AppKeyRotated } from "@weft/sdk";

import { ago } from "./when.ts";

/** How the key stands, in a line: "Rotated by octocat 2 minutes ago. Production holds the key now in use." */
export function keyStanding(key: AppKey, now = Date.now()): string {
  const rotated =
    key.rotated_by !== undefined && key.rotated_at !== undefined
      ? `Rotated by ${key.rotated_by} ${ago(key.rotated_at, now)}.`
      : "Never rotated.";
  // The dashboard promotes nothing that production serves already, so it is the command that is named.
  if (key.production_serves_preview !== undefined)
    return `${rotated} Production serves ${key.production_serves_preview}, made as a preview, which holds the previews' key: its app refuses its background jobs, queues none and keeps no blob until it is built as production's. Run weft promote ${key.project} ${key.production_serves_preview}`;
  switch (key.production_holds_it) {
    case true:
      return `${rotated} Production holds the key now in use.`;
    case false:
      return `${rotated} Production holds a key rotated since, which is refused: its app queues no job and keeps no blob until production is deployed again.`;
    default:
      return `${rotated} Production serves nothing yet: its first deploy is given the key now in use.`;
  }
}

/** What a rotation did, in the lines `weft` says it in: the old key refused, and production deployed again to give its
 * app the new one, or why not. */
export function afterRotation(rotated: AppKeyRotated): string {
  const name = rotated.key.project;
  const production = rotated.redeploys.find((redeploy) => redeploy.environment === "production");
  const again = production ? "Deploying production again so its app is given the new key." : undefined;
  const kept = (rotated.kept ?? []).map((why) => `${why}.`);
  // Production that serves nothing holds no key; one that does holds the old key until a deploy gives it the new one.
  const until =
    production || rotated.key.production_holds_it !== false
      ? undefined
      : `Until production is deployed again, ${name}'s app's key is refused.`;
  return [
    `Rotated ${name}'s production key: the old key is refused from now on. Jobs already queued are still delivered.`,
    again,
    ...kept,
    until,
  ]
    .filter((line) => line !== undefined)
    .join("\n");
}
