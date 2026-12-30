"use client";

// The line on the row of a deployment that production's server has yet to build: what visitors get until it has. Its code
// loads only for a row that has one.

import type { Deployment } from "@weft/sdk";
import { Words } from "@weft/ui";

import { movingOver } from "./moving-over-words.ts";

/** `among`: the project's deployments, one of which is served meanwhile. */
export function MovingOver({ deployment, among }: { deployment: Deployment; among: readonly Deployment[] }) {
  const { moving_over: over, also_moving_over: also = [], runs_on: servers } = deployment;
  if (!over) return null;
  return (
    <p className="whitespace-pre-line text-sm text-muted-foreground">
      <Words text={movingOver([over, ...also], among, servers)} />
    </p>
  );
}
