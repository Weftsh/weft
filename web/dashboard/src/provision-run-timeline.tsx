"use client";

// Live run timeline for a server still provisioning or not yet installed. Prefers API `timeline`
// when present; otherwise seeds steps from status. Raw logs open the install log when passed.

import type { Server } from "@weft/sdk";
import { useMemo } from "react";

import { LiveRunTimelineCard } from "./live-run-timeline.tsx";
import {
  buildTimeline,
  eventsFromLogs,
  PROVISION_STEPS,
  provisionTerminal,
  seedProvision,
  type ProgressEvent,
} from "./run-timeline.ts";

function seedEvents(status: string, hasAddress: boolean, at: number): ProgressEvent[] {
  const seed = seedProvision(status, hasAddress);
  if (seed.active === undefined) return [];
  const events: ProgressEvent[] = [];
  if (seed.completeThrough !== undefined) {
    for (let i = 0; i <= seed.completeThrough; i += 1) {
      events.push({ step: PROVISION_STEPS[i]!.id, done: true, at });
    }
  }
  events.push({
    step: PROVISION_STEPS[seed.active]!.id,
    done: false,
    at,
    ...(seed.waiting ? { subStatus: seed.waiting } : {}),
  });
  return events;
}

export function ProvisionRunTimeline({
  server,
  cloudProvider,
  oldSince,
  installLog,
  onOpenLogs,
}: {
  readonly server: Server;
  readonly cloudProvider?: string;
  /** When the server was read, once that is old. */
  readonly oldSince: number | undefined;
  readonly installLog?: string;
  readonly onOpenLogs?: () => void;
}) {
  const timeline = useMemo(() => {
    const fromLog = installLog
      ? eventsFromLogs(installLog.split("\n").map((text, i) => ({ at: server.first_seen + i, text })))
      : [];
    const events =
      fromLog.length || server.timeline
        ? fromLog
        : seedEvents(server.status, Boolean(server.address), server.first_seen);
    const chips = [cloudProvider, server.host].filter((c): c is string => Boolean(c));
    return buildTimeline({
      kind: "provision",
      title: server.id,
      chips,
      startedAt: server.first_seen,
      terminal: provisionTerminal(server.status),
      api: server.timeline,
      events,
    });
  }, [server, cloudProvider, installLog]);

  return <LiveRunTimelineCard timeline={timeline} oldSince={oldSince} onOpenLogs={onOpenLogs} />;
}
