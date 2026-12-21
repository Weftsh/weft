"use client";

// Below the charts, what each server's router kept of the period (decision 0099): the routes that took the most
// requests, and the slowest requests. A server that did not answer is named, and left out.

import type { FullMetrics } from "@weft/sdk";
import { Notice } from "@weft/ui";

import { Busiest } from "./metrics-busiest.tsx";
import { Slowest } from "./metrics-slowest.tsx";
import type { Missing } from "./use-full-metrics.ts";

/** The servers that did not answer, named, so a gap in what is shown has a reason beside it. */
export function MissingServers({ missing, what }: { missing: readonly Missing[]; what: string }) {
  if (missing.length === 0) return null;
  const named = missing.map((m) => `${m.server} (${m.why})`).join(", ");
  return <Notice>{`Left out of ${what}: ${named}.`}</Notice>;
}

/** The busiest routes and slowest requests, side by side where there is room; nothing when nothing was counted. */
export function RoutesAndSlowest({ name, metrics }: { name: string; metrics?: FullMetrics }) {
  if (!metrics?.routes.length) return null;
  return (
    <div className="grid items-start gap-4 lg:grid-cols-2">
      <Busiest name={name} metrics={metrics} />
      <Slowest name={name} metrics={metrics} />
    </div>
  );
}
