// That an app went over its memory, in the words of the Deployments tab: which limit it had, how often it happened in the
// last 24 hours, and what to do about it. Production's stand above the list, any other deployment's on its row.

import type { Deployment, OverMemory, Project } from "@weft/sdk";

import { isRemoved } from "./removed.ts";
import { grouped } from "./server-apps-words.ts";

/** The most memory an app can be given (`MOST_MEMORY_MB` in `weft-domain`). */
const MOST_APP_MB = 65_536;

/** What stands before the time it last happened: "Production went over its 128 MB of memory". */
export function wentOver({ limit_mb: limit }: OverMemory, production: boolean): string {
  return `${production ? "Production went" : "Went"} over its ${grouped(limit)} MB of memory`;
}

/** What stands after that time: "and was started again (3 times in the last 24 hours)." */
export function startedAgain({ times }: OverMemory): string {
  return `and was started again${times > 1 ? ` (${grouped(times)} times in the last 24 hours)` : ""}.`;
}

/** Whether its project's Settings can give it more than it had. */
export function canHaveMore({ limit_mb: limit }: OverMemory): boolean {
  return limit < MOST_APP_MB;
}

/** What is said of a `deployment` of `project`: nothing of a removed one, nor once the project is taken down, for nothing
 * of either runs any more. */
export function overMemoryOf(project: Pick<Project, "taken_down">, deployment: Deployment): OverMemory | undefined {
  if (project.taken_down || isRemoved(deployment)) return undefined;
  return deployment.app?.over_memory;
}
