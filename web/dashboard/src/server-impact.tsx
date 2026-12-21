"use client";

// Shared impact lines for Destroy, Remove and Drain confirmations: which apps the server hosts and which of those
// have nowhere else to go, in the same words the row already uses.

import type { Server } from "@weft/sdk";
import type { ReactNode } from "react";

import { hostedApps, hostedStates, soleApps, type HostedApp } from "./destroy-impact.ts";

function AppList({ apps, soleNote }: { apps: readonly HostedApp[]; soleNote: (app: HostedApp) => string }) {
  return (
    <ul className="list-disc pl-5">
      {apps.map((app) => (
        <li key={app.name}>
          <span className="font-mono text-foreground">{app.name}</span>
          {soleNote(app)}
        </li>
      ))}
    </ul>
  );
}

/** Hosted apps block for a destroy / remove / drain dialog. */
export function HostedAppsImpact({
  server,
  peers,
  empty,
  soleWarning,
  soleNote,
}: {
  server: Server;
  peers: readonly Server[];
  empty: string;
  soleNote: (app: HostedApp) => string;
  soleWarning?: (sole: readonly string[]) => ReactNode;
}) {
  const apps = hostedApps(server, peers);
  const states = hostedStates(server.states);
  const sole = soleApps(apps);
  return (
    <div className="grid gap-1">
      <p className="font-medium text-foreground">Hosted apps</p>
      {apps.length === 0 ? (
        <p>{empty}</p>
      ) : (
        <>
          <AppList apps={apps} soleNote={soleNote} />
          {states ? <p>{states} on this server, as it last said.</p> : null}
          {sole.length > 0 && soleWarning ? soleWarning(sole) : null}
        </>
      )}
    </div>
  );
}

/** Apps-that-will-move block for a drain dialog. */
export function MovingAppsImpact({ server, peers }: { server: Server; peers: readonly Server[] }) {
  const apps = hostedApps(server, peers);
  const states = hostedStates(server.states);
  return (
    <div className="grid gap-1">
      <p className="font-medium text-foreground">Apps that will move</p>
      {apps.length === 0 ? (
        <p>Runs no apps; draining only stops new ones landing here.</p>
      ) : (
        <>
          <AppList
            apps={apps}
            soleNote={(app) => (app.sole ? " — only on this server today" : " — also on another server")}
          />
          {states ? <p>{states} on this server, as it last said.</p> : null}
        </>
      )}
    </div>
  );
}
