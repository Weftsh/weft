// What a variable's row says of it, apart from the page so a test can hold it: where it applies, and whether
// production runs without it yet; and what setting one did. A deploy keeps the variables it was built with (the
// agent writes them beside the build), so a variable changed since production's deploy is not what production runs
// until the deploy a change starts is live (decision 0109).

import type { EnvChanged, EnvVar, Project } from "@weft/sdk";

const PLACES: Record<string, string> = { production: "production", preview: "previews" };

/** `a`, `a and b`, `a, b and c`. */
function listed(items: readonly string[]): string {
  return items.length < 2 ? items.join("") : `${items.slice(0, -1).join(", ")} and ${items.at(-1)}`;
}

/** What setting a variable did: where it applies, and what was deployed again so it takes effect, or why not. */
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
  return [`Set ${changed.name} for ${where}${removed}.`, then, ...kept].filter((part) => part !== undefined).join(" ");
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
