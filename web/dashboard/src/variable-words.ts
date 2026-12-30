// What a variable's row says of it, apart from the page so a test can hold it: where it applies, and whether
// production runs without it yet; and what setting one did. A deploy keeps the variables it was built with (the
// agent writes them beside the build), so a variable changed since production's deploy is not what production runs
// until the deploy a change starts is live (decision 0109). And what an edit asks before it takes a value away.

import type { EnvChanged, EnvVar, Project } from "@weft/sdk";

const PLACES: Record<string, string> = { production: "production", preview: "previews" };

/** `a`, `a and b`, `a, b and c`. */
function listed(items: readonly string[]): string {
  return items.length < 2 ? items.join("") : `${items.slice(0, -1).join(", ")} and ${items.at(-1)}`;
}

/** What setting a variable did: where it applies, and what was deployed again so it takes effect, or a line for
 * each environment that was not, with why. */
export function afterSet(changed: EnvChanged): string {
  const places = (environments: readonly string[]) =>
    listed(environments.map((environment) => PLACES[environment] ?? environment));
  const where = places(changed.environments);
  const gone = changed.removed_from ?? [];
  if (gone.length === 0 && changed.unchanged?.length === changed.environments.length) {
    return `${changed.name} is as it was: it keeps its value for ${where}.`;
  }
  const again = (changed.redeploys ?? []).map((redeploy) =>
    redeploy.environment === "production" ? "production" : `the preview of ${redeploy.branch}`,
  );
  const kept = (changed.kept ?? []).map((why) => `${why}.`);
  const then =
    again.length > 0
      ? `Deploying ${listed(again)} again so ${again.length === 1 ? "it takes" : "they take"} it.`
      : kept.length > 0
        ? undefined
        : "It applies from the next deploy.";
  const removed = gone.length > 0 ? ` and removed it from ${places(gone)}` : "";
  const set = `Set ${changed.name} for ${where}${removed}.`;
  return [then === undefined ? set : `${set} ${then}`, ...kept].join("\n");
}

/** The environment an edit takes the variable's value from: one it had, no longer ticked. An edit names one at the least,
 * so there is never a second. */
export function takenFrom(had: readonly string[], ticked: readonly string[]): string | undefined {
  return had.find((environment) => !ticked.includes(environment));
}

/** What a person is asked before an edit takes `key`'s value away from `environment` of `project` (decision 0042). */
export function takingAway(key: string, environment: string, project: string) {
  const place = PLACES[environment] ?? environment;
  const confirmLabel = `Remove ${key} from ${place}`;
  return {
    title: `${confirmLabel}?`,
    consequence: `Saves your changes, removes the value ${key} has in ${place} of ${project}, and deploys again what runs there so it goes without it. This cannot be undone.`,
    confirmLabel,
  };
}

/** Where a variable applies, in one phrase: both is the usual case, and "only" marks the exception. */
export function appliesIn(environments: readonly string[]): string {
  const production = environments.includes("production");
  const previews = environments.includes("preview");
  if (production && previews) return "Production and previews";
  return production ? "Production only" : "Previews only";
}

/** Whether production runs without this value: set for production since production's deploy was made. */
export function awaitsDeploy(variable: EnvVar, production: Project["production"]): boolean {
  return (
    production !== undefined &&
    variable.environments.includes("production") &&
    variable.updated_at > production.created_at
  );
}
