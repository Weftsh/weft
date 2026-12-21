// The build job the agent steps are driving in this browser run: shared so deployments.feature and
// live-run-timeline.feature can print more lines on the same claim.

import type { Claimed } from "./fixtures.ts";

let running: Claimed | undefined;

export function setRunningBuild(job: Claimed | undefined): void {
  running = job;
}

export function getRunningBuild(): Claimed | undefined {
  return running;
}
