"use client";

// One server on the servers page. What it is and whether it is up; where it is (its host, or the cloud account
// Weft made it in) and its agent; a bar of the memory its apps set aside, which says so when no other app fits,
// the first thing to look at when a deploy waits for a server, and how many more fit; the apps it runs, and how many
// of them run, idle or sleep (decision 0097); and what it takes, in one line,
// changed only when asked for. A server not installed yet shows how to install it instead; one installed over SSH,
// or whose key was revoked, the key Weft holds for it (decision 0070); one Weft made in a cloud account can be
// destroyed, and any other removed (decision 0063). One running apps can be drained, and a draining one stopped; every move onto or off it,
// and each custom domain it still forwards after a move, is named under its apps (decision 0071). Any can be
// diagnosed: what Weft knows of it saved as a file for support (decision 0081).

import type { Cloud, Edge, Server } from "@weft/sdk";
import { Badge, Button, cx, type Tone } from "@weft/ui";
import { useEffect, useRef, useState } from "react";

import { inStates } from "./app-words.ts";
import { providerName } from "./cloud-words.ts";
import { WhenCurrent } from "./current.tsx";
import { forgetInstall, useInstall } from "./installs.ts";
import { projectHref } from "./links.ts";
import { later } from "./later.tsx";
import { ServerHygiene } from "./server-hygiene.tsx";
import { serverNeedsTimeline } from "./server-needs-timeline.ts";
import { forwards, moving, offlineWords, roomOn, seen, seenAt, takes, type Room } from "./server-words.ts";
import { useNow } from "./use-now.ts";
import { at } from "./when.ts";

// The forms load after the list (see servers-page.tsx).
const InstallServer = later(() => import("./install-server.tsx").then((m) => m.InstallServer));
const Installed = later(() => import("./install-server.tsx").then((m) => m.Installed));
const Takes = later(() => import("./server-takes.tsx").then((m) => m.Takes));
const DestroyServer = later(() => import("./destroy-server.tsx").then((m) => m.DestroyServer));
const RemoveServer = later(() => import("./remove-server.tsx").then((m) => m.RemoveServer));
const SshKey = later(() => import("./ssh-key.tsx").then((m) => m.SshKey));
const DrainServer = later(() => import("./drain-server.tsx").then((m) => m.DrainServer));
const UndrainServer = later(() => import("./drain-server.tsx").then((m) => m.UndrainServer));
const ProvisionRunTimeline = later(
  () => import("./provision-run-timeline.tsx").then((m) => m.ProvisionRunTimeline),
  true,
);
const DiagnoseServer = later(() => import("./diagnose-server.tsx").then((m) => m.DiagnoseServer));

const TONES: Record<string, Tone> = {
  online: "good",
  offline: "bad",
  provisioning: "busy",
  draining: "busy",
};

function Memory({ room }: { room: Room }) {
  return (
    <div className="grid gap-1.5">
      {room.used !== undefined ? (
        <div
          role="meter"
          aria-label="Memory its apps set aside"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(room.used * 100)}
          className="h-1.5 overflow-hidden rounded-full bg-muted"
        >
          <div
            className={cx("h-full rounded-full", room.full ? "bg-busy" : "bg-foreground/60")}
            style={{
              width: `${Math.max(room.used * 100, room.used > 0 ? 2 : 0)}%`,
            }}
          />
        </div>
      ) : null}
      <p className="text-xs text-muted-foreground">
        {room.text}
        {room.fits ? ` · ${room.fits}` : null}
        {room.full ? <span className="font-medium text-busy"> · full: new apps wait for another server</span> : null}
      </p>
    </div>
  );
}

/** The apps placed on a server; with none, whether it will take some: a draining server never will. */
function Apps({
  apps,
  takesApps,
  states,
}: {
  apps: readonly string[];
  takesApps: boolean;
  /** "1 running, 2 frozen", as the server last said (decision 0097). */
  states: string;
}) {
  return (
    <p className="flex flex-wrap items-baseline gap-x-3 gap-y-1 text-sm">
      <span className="text-muted-foreground">
        {apps.length ? "Runs" : takesApps ? "Runs nothing yet" : "Runs nothing"}
      </span>
      {apps.map((app) => (
        <a
          key={app}
          href={projectHref(app.replace(/ previews$/, ""))}
          className="min-w-6 py-0.5 font-mono text-accent hover:underline"
        >
          {app}
        </a>
      ))}
      {apps.length && states ? <span className="text-muted-foreground">{states}</span> : null}
    </p>
  );
}

/** Each move onto or off the server and what it waits for, then each custom domain it still forwards and the record
 * that ends that (decision 0071). */
function Moves({ server }: { server: Server }) {
  const lines = [...(server.moving ?? []).map(moving), ...(server.forwards ?? []).flatMap(forwards)];
  if (lines.length === 0) return null;
  return (
    <ul aria-label={`Moves on ${server.id}`} className="grid gap-1 text-sm">
      {lines.map((line) => (
        <li key={line} className="text-busy">
          {line}
        </li>
      ))}
    </ul>
  );
}

function What({ server, onChanged }: { server: Server; onChanged: () => void }) {
  const [changing, setChanging] = useState(false);
  const labels = server.labels ?? [];
  return (
    <div className="grid gap-2">
      <p className="flex flex-wrap items-center gap-x-3 text-sm text-muted-foreground">
        {takes(labels)}
        <Button
          variant="link"
          aria-expanded={changing}
          aria-label={`${changing ? "Done changing" : "Change"} what ${server.id} takes`}
          onClick={() => setChanging(!changing)}
        >
          {changing ? "Done" : "Change"}
        </Button>
      </p>
      {changing ? (
        <WhenCurrent>
          <Takes server={server} onSaved={onChanged} />
        </WhenCurrent>
      ) : null}
    </div>
  );
}

interface RowProps {
  server: Server;
  /** Every server of the team, so Destroy / Remove / Drain can name apps with nowhere else to go. */
  peers: readonly Server[];
  cloud?: Cloud | undefined;
  edge?: Edge | undefined;
  /** When the list was read, once it is old: from then on the row counts no time up. */
  oldSince: number | undefined;
  onChanged: () => void;
  onRemoved: (said: string) => void;
}

export function ServerRow({ server, peers, cloud, edge, oldSince, onChanged, onRemoved }: RowProps) {
  const now = useNow(60_000);
  // Only the tab that pressed an install button knows of it (decision 0224).
  const install = useInstall(server.id);
  const installing = install && install.state !== "refused" ? install.since : undefined;
  const installed = install?.state === "installed" ? install.installed : undefined;
  const openInstallLog = useRef<HTMLElement | null>(null);
  const room = roomOn(server);
  const provider = cloud?.provider;
  // While it is made its host is the provider's id and the region ("hetzner fsn1"); once its agent calls it has none.
  const where = provider
    ? `Made in ${(server.host ?? provider).replace(provider, providerName(provider))}`
    : server.host;
  const agent = server.agent_version !== "-" ? `agent ${server.agent_version}` : undefined;
  const running = server.status !== "not installed" && server.status !== "provisioning";
  // A draining server takes no new apps whatever its labels say, so it says nothing of what it takes.
  const takesApps = server.status !== "draining" && server.status !== "removed";
  // What the install did is said while this page shows it, and no more once somebody left with the server up.
  useEffect(() => (running ? () => forgetInstall(server.id) : undefined), [server.id, running]);
  const showTimeline = serverNeedsTimeline(server.status, installing !== undefined);
  return (
    <li aria-label={server.id} className="grid gap-3 px-4 py-4">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="grid min-w-0 gap-0.5">
          <p className="flex flex-wrap items-center gap-2">
            <span className="break-all font-mono text-sm font-medium">{server.id}</span>
            <Badge tone={TONES[server.status] ?? "neutral"}>{server.status}</Badge>
          </p>
          {where || agent ? (
            <p className="break-all text-xs text-muted-foreground">{[where, agent].filter(Boolean).join(" · ")}</p>
          ) : null}
        </div>
        <span className="text-xs text-muted-foreground" title={at(seenAt(server))}>
          {seen(server, oldSince === undefined ? undefined : now)}
        </span>
      </div>
      {showTimeline ? (
        <ProvisionRunTimeline
          server={server}
          since={installing}
          oldSince={oldSince}
          installLog={installed?.log}
          onOpenLogs={
            installed
              ? () => {
                  const details = openInstallLog.current?.closest("details");
                  if (details) details.open = true;
                }
              : undefined
          }
        />
      ) : null}
      {server.status === "offline" ? <p className="text-sm">{offlineWords(server)}</p> : null}
      {room ? <Memory room={room} /> : null}
      {running ? <ServerHygiene server={server} /> : null}
      {running ? (
        <Apps
          apps={server.apps ?? []}
          takesApps={takesApps && server.status !== "offline"}
          states={server.states ? inStates(server.states) : ""}
        />
      ) : null}
      <Moves server={server} />
      {installed ? (
        <div
          ref={(el) => {
            openInstallLog.current = el;
          }}
        >
          <Installed installed={installed} />
        </div>
      ) : null}
      {server.add_key ? (
        <InstallServer
          id={server.id}
          user={server.host?.split("@")[0]}
          addKey={server.add_key}
          installCommand={server.install_command}
          onInstalled={onChanged}
        />
      ) : null}
      {takesApps && server.labels?.length ? <What server={server} onChanged={onChanged} /> : null}
      {/* Not installed yet, the install above says how to add the key, and there is nothing to say of it here. Drawn from
          an earlier visit there is no install either: its commands are never kept (decision 0263). */}
      {server.ssh_key === "revoked" || (server.ssh_key === "held" && server.status !== "not installed") ? (
        <SshKey server={server} onChanged={onChanged} />
      ) : null}
      {/* Safe actions left; Destroy / Remove on their own row on a phone, and past a rule on a desktop, so they
          cannot be fat-fingered next to Diagnose. */}
      <div className="flex w-full flex-wrap items-center gap-2">
        <DiagnoseServer id={server.id} />
        {/* Only an active server with apps on it has something to move off. */}
        {(server.status === "online" || server.status === "offline") && (server.apps?.length ?? 0) > 0 ? (
          <DrainServer server={server} peers={peers} onDrained={onRemoved} />
        ) : null}
        {server.status === "draining" ? <UndrainServer id={server.id} onUndrained={onRemoved} /> : null}
        <div className="flex min-w-0 basis-full justify-end border-t border-border pt-3 sm:ml-auto sm:basis-auto sm:border-l sm:border-t-0 sm:pl-3 sm:pt-0">
          {provider && cloud ? (
            <DestroyServer
              server={server}
              peers={peers}
              cloud={provider}
              cloudAccount={cloud}
              edge={edge}
              onDestroyed={onRemoved}
            />
          ) : (
            <RemoveServer server={server} peers={peers} onRemoved={onRemoved} />
          )}
        </div>
      </div>
    </li>
  );
}
