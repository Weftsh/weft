"use client";

// Live run timeline for a server Weft makes, or one this page installs. Prefers API `timeline` when present; otherwise
// seeds steps from status. Raw logs open the install log when passed. The row names the server and its provider right
// above it, so its title is the step it is at.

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
  since,
  oldSince,
  installLog,
  onOpenLogs,
}: {
  readonly server: Server;
  /** When what it shows began: the press of an install button, or else when Weft first knew the server. */
  readonly since?: number;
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
    const built = buildTimeline({
      kind: "provision",
      connected: server.status === "not installed",
      title: "",
      chips: [],
      startedAt: server.first_seen,
      terminal: provisionTerminal(server.status),
      api: server.timeline,
      events,
    });
    return { ...built, title: built.steps[built.stepOf - 1]?.name ?? "", startedAt: since ?? built.startedAt };
  }, [server, since, installLog]);

  return <LiveRunTimelineCard timeline={timeline} oldSince={oldSince} onOpenLogs={onOpenLogs} />;
}
