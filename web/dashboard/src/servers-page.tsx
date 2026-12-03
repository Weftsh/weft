"use client";

// The team's servers (decision 0016): each one's state, the apps placed on it, its memory and what it takes, and
// a form to connect another over SSH. A team's servers are its own: no other team's apps run on them. The list
// is read again every few seconds, so a server just installed shows as online without reloading the page. The
// forms (connect, install, what a server takes) load after the list, which is what most visits are for, so the
// page keeps to its JavaScript budget (decision 0042).

import type { Server } from "@weft/sdk";
import { Card, Notice, Words } from "@weft/ui";
import dynamic from "next/dynamic";
import { useEffect } from "react";

import { Loading } from "./loading.tsx";
import { ServerRow } from "./server-row.tsx";
import { Shell } from "./session.tsx";
import { useOperation, type Read } from "./use-operation.ts";

const EVERY_MS = 5000;

const ConnectServer = dynamic(() => import("./connect-server.tsx").then((m) => m.ConnectServer), { loading: Loading });

function ServerList({ read }: { read: Read<readonly Server[]> }) {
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
        <ServerRow key={server.id} server={server} onChanged={read.reload} />
      ))}
    </ul>
  );
}

function Servers() {
  const servers = useOperation("servers.list", {});
  const { reload } = servers;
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
      <ServerList read={servers} />
      <Card title="Connect a server">
        <ConnectServer onConnected={reload} />
      </Card>
    </div>
  );
}

export function ServersPage() {
  return <Shell page="servers">{() => <Servers />}</Shell>;
}
