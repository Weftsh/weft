// What a deployment was made of, in a word. Apart from standing.ts, which only the projects page needs (decision 0042).

import type { Deployment } from "@weft/sdk";

/** `branch@commit`, or the branch alone when the deploy named no commit. */
export function source(deployment: Pick<Deployment, "branch" | "commit">): string {
  return deployment.commit ? `${deployment.branch}@${deployment.commit.slice(0, 7)}` : deployment.branch;
}
