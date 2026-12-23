// Which of a project's deployments an address serves, so a row shows an address only where opening it shows that
// deployment: production's for the one production serves, and a branch's preview address for the newest ready
// deployment of that branch, which is the one its preview serves (the routing table, `bins/control-plane`). An
// older deployment of a branch has no address of its own; its preview address shows something newer.

import type { Deployment } from "@weft/sdk";

/** For each deployment an address serves, that address; `deployments` newest first, as the API lists them. */
export function servesAt(deployments: readonly Deployment[]): ReadonlyMap<string, string> {
  const at = new Map<string, string>();
  const previewed = new Set<string>();
  for (const deployment of deployments) {
    if (deployment.status !== "ready") continue;
    // Production's build of a promoted preview is never its branch's (decision 0248).
    if (deployment.promoted_from !== undefined && !deployment.production) continue;
    const newestOfBranch = !previewed.has(deployment.branch);
    if (deployment.promoted_from === undefined) previewed.add(deployment.branch);
    if (deployment.production || newestOfBranch) at.set(deployment.id, deployment.url);
  }
  return at;
}
