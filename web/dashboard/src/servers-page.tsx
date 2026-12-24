"use client";

// The team's servers (decision 0016): each one's state, the apps placed on it, its memory and what it takes; the
// cloud accounts Weft makes servers in, once there are any; "Add a server", which connects a box over SSH or a
// cloud account; and where the servers keep their builds, on their own disks or in the team's bucket. A team's servers are its own: no other team's apps run on them. The list is read again a few
// seconds after each answer, so a server just installed shows as online without reloading the page; when the next is
// late or fails, the last one stays, and says that it is old. A removed server leaves the list,
// and what removing it said (what is left to run on it, when anything is) stays above the list. The forms (adding, installing,
// what a server takes) load after the list, which is what most visits are for, so the page keeps to its JavaScript
// budget (decision 0042).

import type { Cloud, Edge, Server } from "@weft/sdk";
import { Card, Notice, Words } from "@weft/ui";
import { useCallback, useState } from "react";

import { later } from "./later.tsx";
import { Coming, isOld, Old, useUnanswered } from "./old-answer.tsx";
import { Reveal } from "./reveal.tsx";
import { HygieneNote } from "./server-hygiene.tsx";
import { ServerRow } from "./server-row.tsx";
import { inTeam } from "./server-words.ts";
import { Shell } from "./session.tsx";
import { useOperation } from "./use-operation.ts";

const AddServer = later(() => import("./add-server.tsx").then((m) => m.AddServer));
const Clouds = later(() => import("./clouds.tsx").then((m) => m.Clouds));
const Storage = later(() => import("./storage.tsx").then((m) => m.Storage));

/** How long after each answer the page reads again, in milliseconds. */
const EVERY_MS = 5000;

/** Which cloud account made each server, by id. */
function madeIn(clouds: readonly Cloud[] | undefined): ReadonlyMap<string, Cloud> {
  return new Map((clouds ?? []).flatMap((cloud) => cloud.servers.map((id) => [id, cloud] as const)));
}

interface ListProps {
  servers: readonly Server[];
  clouds: ReadonlyMap<string, Cloud>;
  edge?: Edge | undefined;
  /** When the list was read, once it is old. */
  oldSince: number | undefined;
  onChanged: () => void;
  onRemoved: (said: string) => void;
}

function ServerList({ servers, clouds, edge, oldSince, onChanged, onRemoved }: ListProps) {
  if (servers.length === 0) {
    return (
      <Card>
        <p className="text-sm">
          <Words text="No servers yet: add one above, or run `weft servers connect <host>`. Until then, deploys wait for one." />
        </p>
      </Card>
    );
  }
  return (
    <div className="grid gap-2">
      <ul aria-label="Servers" className="divide-y divide-border rounded-lg border border-border bg-card">
        {servers.map((server) => (
          <ServerRow
            key={server.id}
            server={server}
            peers={servers}
            cloud={clouds.get(server.id)}
            edge={edge}
            oldSince={oldSince}
            onChanged={onChanged}
            onRemoved={onRemoved}
          />
        ))}
      </ul>
      <HygieneNote servers={servers} />
    </div>
  );
}

function Servers() {
  const servers = useOperation("servers.list", {}, EVERY_MS);
  const clouds = useOperation("clouds.list", {}, EVERY_MS);
  const edge = useOperation("edge.show", {}, EVERY_MS);
  const storage = useOperation("storage.show", {});
  const { reload: reloadServers } = servers;
  const { reload: reloadClouds } = clouds;
  const { reload: reloadEdge } = edge;
  const [said, setSaid] = useState<string>();
  const reload = useCallback(() => {
    reloadServers();
    reloadClouds();
    reloadEdge();
  }, [reloadServers, reloadClouds, reloadEdge]);
  const going = useUnanswered(servers);
  const listed = servers.last && inTeam(servers.last.data);
  const empty = listed?.length === 0 && clouds.last?.data.length === 0;
  return (
    <div className="grid gap-6">
      {/* What removing a server said replaces what adding one did, which would point at a row that has gone. */}
      <Reveal
        key={said ?? ""}
        heading={
          <div className="grid gap-1">
            <h1 className="text-2xl font-semibold tracking-tight">Servers</h1>
            <p className="text-sm text-muted-foreground">Where your apps run. They are your team&apos;s alone.</p>
          </div>
        }
        action="Add a server"
        openAtFirst={empty}
      >
        {(done) => (
          <Card>
            <AddServer
              onAdded={(said) => {
                reload();
                done(said);
              }}
            />
          </Card>
        )}
      </Reveal>
      {said ? <Notice>{said}</Notice> : null}
      {listed || servers.error ? <Old of={going} what="This list is" /> : null}
      {listed ? (
        <ServerList
          servers={listed}
          clouds={madeIn(clouds.last?.data)}
          edge={edge.last?.data.edge}
          oldSince={isOld(going) ? going.at : undefined}
          onChanged={reload}
          onRemoved={(words) => {
            setSaid(words);
            reload();
          }}
        />
      ) : null}
      {!listed && !servers.error ? <Coming what="servers" slow={going.slow} /> : null}
      <Clouds read={clouds} edge={edge} above={[going]} onChanged={reload} />
      <Storage read={storage} onChanged={storage.reload} />
    </div>
  );
}

export function ServersPage() {
  return <Shell page="Servers">{() => <Servers />}</Shell>;
}
