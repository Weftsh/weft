"use client";

// The team's servers (decision 0016): each one's state, the apps placed on it, its memory and what it takes, and
// a form to connect another over SSH. A team's servers are its own: no other team's apps run on them. The list
// is read again every few seconds, so a server just installed shows as online without reloading the page. The
// forms (connect, install, what a server takes) load after the list, which is what most visits are for, so the
// page keeps to its JavaScript budget (decision 0042).

import type { Cloud, Server } from "@weft/sdk";
import { Card, Notice, Words } from "@weft/ui";
import dynamic from "next/dynamic";
import { useCallback, useEffect } from "react";

import { Loading } from "./loading.tsx";
import { ServerRow } from "./server-row.tsx";
import { Shell } from "./session.tsx";
import { useOperation, type Read } from "./use-operation.ts";

const EVERY_MS = 5000;

const ConnectServer = dynamic(() => import("./connect-server.tsx").then((m) => m.ConnectServer), { loading: Loading });
const Clouds = dynamic(() => import("./clouds.tsx").then((m) => m.Clouds), { loading: Loading });

/** Which cloud account made each server, by id. */
function madeIn(clouds: readonly Cloud[] | undefined): ReadonlyMap<string, string> {
  return new Map((clouds ?? []).flatMap((cloud) => cloud.servers.map((id) => [id, cloud.provider] as const)));
}

interface ListProps {
  read: Read<readonly Server[]>;
  clouds: ReadonlyMap<string, string>;
  onChanged: () => void;
}

function ServerList({ read, clouds, onChanged }: ListProps) {
  if (read.error) return <Notice tone="error">{read.error.message}</Notice>;
  if (!read.data) {
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading servers…
      </p>
    );
  }
  if (read.data.length === 0) {
    return (
      <Card>
        <p className="text-sm">
          <Words text="No servers yet. Connect one below, or with `weft servers connect <host>`: any Linux box Weft can reach over SSH." />
        </p>
      </Card>
    );
  }
  return (
    <ul aria-label="Servers" className="divide-y divide-border rounded-lg border border-border bg-card">
      {read.data.map((server) => (
        <ServerRow key={server.id} server={server} cloud={clouds.get(server.id)} onChanged={onChanged} />
      ))}
    </ul>
  );
}

function Servers() {
  const servers = useOperation("servers.list", {});
  const clouds = useOperation("clouds.list", {});
  const { reload: reloadServers } = servers;
  const { reload: reloadClouds } = clouds;
  const reload = useCallback(() => {
    reloadServers();
    reloadClouds();
  }, [reloadServers, reloadClouds]);
  useEffect(() => {
    const timer = setInterval(reload, EVERY_MS);
    return () => clearInterval(timer);
  }, [reload]);
  return (
    <div className="grid gap-6">
      <div className="grid gap-1">
        <h1 className="text-2xl font-semibold tracking-tight">Servers</h1>
        <p className="text-sm text-muted-foreground">
          Your apps run on servers you bring: any Linux box Weft can reach over SSH. They are your team&apos;s alone.
        </p>
      </div>
      <ServerList read={servers} clouds={madeIn(clouds.data)} onChanged={reload} />
      <Card title="Connect a server">
        <ConnectServer onConnected={reload} />
      </Card>
      <Clouds read={clouds} onChanged={reload} />
    </div>
  );
}

export function ServersPage() {
  return <Shell page="servers">{() => <Servers />}</Shell>;
}
