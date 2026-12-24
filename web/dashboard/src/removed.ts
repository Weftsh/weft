// The words of a preview that is removed, or was (decision 0258): what a person is told before, and what its deployments'
// rows say after. A removed deployment that production serves is production's, and its row stays as it was.

import type { Deployment } from "@weft/sdk";

/** What removing a branch's preview does: read before it is asked for, by a person and by a browser agent. */
export const REMOVES_PREVIEW =
  "Its address stops answering within seconds. Its deployments and their build logs stay in this list. Production is not touched. Push or deploy the branch again to bring it back.";

/** Whether `deployment` went with its branch's preview, and production does not serve it. */
export function isRemoved(deployment: Deployment): boolean {
  return deployment.removed_at !== undefined && !deployment.production;
}

/** Who removed it: a person or a token by name, or Weft, days after GitHub said that the branch was deleted. */
export function removedBy(by: string | undefined): string {
  return by === "github" ? "Removed: its branch was deleted" : `Removed by ${by ?? "someone"}`;
}
