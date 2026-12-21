"use client";

// Live run timeline for one deployment: follows build logs while building, prefers API `timeline`
// when present, and opens Build output for raw logs.

import { call, type Deployment } from "@weft/sdk";
import { useMemo } from "react";

import { LiveRunTimelineCard } from "./live-run-timeline.tsx";
import { buildTimeline, deployTitle, eventsFromLogs } from "./run-timeline.ts";
import { useLog } from "./use-log.ts";

export function DeployRunTimeline({
  name,
  deployment,
  defaultOpen = false,
  onOpenLogs,
}: {
  readonly name: string;
  readonly deployment: Deployment;
  readonly defaultOpen?: boolean;
  readonly onOpenLogs?: () => void;
}) {
  const building = deployment.status === "building";
  const id = deployment.id;
  const read = (after: number | undefined, signal: AbortSignal) =>
    call("deployments.logs", after === undefined ? { name, id } : { name, id, after: String(after) }, { signal });
  const { lines } = useLog(`timeline ${id} ${deployment.status}`, read, building);

  const timeline = useMemo(() => {
    const logEvents = eventsFromLogs(lines ?? []);
    const server = deployment.runs_on?.[0]?.server ?? deployment.app?.server;
    const chips = [deployment.branch, server].filter((c): c is string => Boolean(c));
    const terminal = deployment.status === "ready" ? "ready" : deployment.status === "failed" ? "failed" : undefined;
    return buildTimeline({
      kind: "deploy",
      title: deployTitle(deployment.branch, deployment.commit),
      chips,
      startedAt: deployment.created_at,
      terminal,
      api: deployment.timeline,
      events: logEvents,
      waiting: building ? (deployment.waits ?? "Starting") : undefined,
    });
  }, [deployment, lines, building]);

  return <LiveRunTimelineCard timeline={timeline} defaultOpen={defaultOpen} onOpenLogs={onOpenLogs} />;
}
