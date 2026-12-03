"use client";

// One server on the servers page: its state in words, where it is reached, its agent, the memory its apps set
// aside, the apps themselves, and what it takes. A server not installed yet shows how to install it instead; one
// Weft made in a cloud account says which, and can be destroyed.

import type { Server, ServerInstalled } from "@weft/sdk";
import { Badge, type Tone } from "@weft/ui";
import dynamic from "next/dynamic";
import { useState, type ReactNode } from "react";

import { projectHref } from "./links.ts";
import { Loading } from "./loading.tsx";
import { ago, at } from "./when.ts";

// The forms load after the list (see servers-page.tsx).
const InstallServer = dynamic(() => import("./install-server.tsx").then((m) => m.InstallServer), { loading: Loading });
const Installed = dynamic(() => import("./install-server.tsx").then((m) => m.Installed), { loading: Loading });
const Takes = dynamic(() => import("./server-takes.tsx").then((m) => m.Takes), { loading: Loading });
const DestroyServer = dynamic(() => import("./destroy-server.tsx").then((m) => m.DestroyServer), { loading: Loading });

const TONES: Record<string, Tone> = { online: "good", offline: "bad", provisioning: "busy", draining: "busy" };

const number = new Intl.NumberFormat("en");

function memory(server: Server): string | undefined {
  const reserved = `${number.format(server.reserved_mb)} MB`;
  if (server.memory_mb !== undefined) return `${reserved} of ${number.format(server.memory_mb)} MB set aside`;
  return server.reserved_mb > 0 ? `${reserved} set aside` : undefined;
}

/** When the server was last heard of, in the words its state calls for. */
function seen(server: Server): string {
  if (server.status === "not installed") return `connected ${ago(server.first_seen)}`;
  if (server.status === "provisioning") return `made ${ago(server.first_seen)}`;
  return `last called ${ago(server.last_seen)}`;
}

function Apps({ apps }: { apps: readonly string[] }) {
  if (apps.length === 0) return <>None yet</>;
  return (
    <span className="flex flex-wrap gap-x-3 gap-y-1">
      {apps.map((app) => (
        <a key={app} href={projectHref(app.replace(/ previews$/, ""))} className="font-mono text-accent hover:underline">
          {app}
        </a>
      ))}
    </span>
  );
}

function Detail({ term, children }: { term: string; children: ReactNode }) {
  return (
    <div className="grid gap-x-4 sm:grid-cols-[7rem_1fr]">
      <dt className="text-muted-foreground">{term}</dt>
      <dd className="min-w-0 break-words">{children}</dd>
    </div>
  );
}

export function ServerRow({ server, cloud, onChanged }: { server: Server; cloud?: string | undefined; onChanged: () => void }) {
  const [installed, setInstalled] = useState<ServerInstalled>();
  const room = memory(server);
  return (
    <li aria-label={server.id} className="grid gap-3 px-4 py-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <span className="break-all font-mono text-sm font-medium">{server.id}</span>
          <Badge tone={TONES[server.status] ?? "neutral"}>{server.status}</Badge>
        </div>
        <span className="text-xs text-muted-foreground" title={at(server.last_seen)}>
          {seen(server)}
        </span>
      </div>
      <dl className="grid gap-1 text-sm">
        {server.host && !cloud ? <Detail term="Reached at">{server.host}</Detail> : null}
        {cloud ? <Detail term="Made in">{server.host ?? cloud}</Detail> : null}
        {server.agent_version !== "-" ? <Detail term="Agent">{server.agent_version}</Detail> : null}
        {room ? <Detail term="Memory">{room}</Detail> : null}
        {server.status !== "not installed" ? (
          <Detail term="Apps">
            <Apps apps={server.apps ?? []} />
          </Detail>
        ) : null}
      </dl>
      {installed ? <Installed installed={installed} /> : null}
      {server.add_key ? (
        <InstallServer
          id={server.id}
          addKey={server.add_key}
          onInstalled={(done) => {
            setInstalled(done);
            onChanged();
          }}
        />
      ) : null}
      {server.labels?.length ? <Takes server={server} onSaved={onChanged} /> : null}
      {cloud ? <DestroyServer id={server.id} cloud={cloud} onDestroyed={onChanged} /> : null}
    </li>
  );
}
