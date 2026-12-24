// Which of a project's deployments an address serves, so a row shows an address only where opening it shows that
// deployment: production's for the one production serves, and a branch's preview address for the newest ready
// deployment of that branch, which is the one its preview serves (the routing table, `bins/control-plane`). An
// older deployment of a branch has no address of its own; its preview address shows something newer. Nothing answers at
// the address of a preview that was removed, while production goes on serving one removed from its branch (decision 0258).

import type { Deployment } from "@weft/sdk";

/** For each deployment an address serves, that address; `deployments` newest first, as the API lists them. */
export function servesAt(deployments: readonly Deployment[]): ReadonlyMap<string, string> {
  const at = new Map<string, string>();
  const previewed = new Set<string>();
  for (const deployment of deployments) {
    if (deployment.status !== "ready") continue;
    if (deployment.production) at.set(deployment.id, deployment.url);
    // As `Revision::answers_for_its_branch` has it: not a removed one (decision 0258), nor production's build of a
    // promoted preview (decision 0248).
    if (deployment.removed_at !== undefined || deployment.promoted_from !== undefined) continue;
    if (!deployment.production && !previewed.has(deployment.branch)) at.set(deployment.id, deployment.url);
    previewed.add(deployment.branch);
  }
  return at;
}
