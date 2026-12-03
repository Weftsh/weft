// What a variable's row says of it, apart from the page so a test can hold it: where it applies, and whether
// production runs without it yet. A deploy keeps the variables it was built with (the agent writes them beside the
// build), so a variable changed since production's deploy is not what production runs.

import type { EnvVar, Project } from "@weft/sdk";

/** Where a variable applies, in one phrase: both is the usual case, and "only" marks the exception. */
export function appliesIn(environments: readonly string[]): string {
  const production = environments.includes("production");
  const previews = environments.includes("preview");
  if (production && previews) return "Production and previews";
  return production ? "Production only" : "Previews only";
}

/** Whether production runs without this value: set for production since production's deploy was made. */
export function awaitsDeploy(variable: EnvVar, production: Project["production"]): boolean {
  return production !== undefined && variable.environments.includes("production") && variable.updated_at > production.created_at;
}
