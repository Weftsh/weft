"use client";

// The team's servers (decision 0016): each one's state, the apps placed on it, its memory and what it takes; the
// cloud accounts Weft makes servers in, once there are any; "Add a server", which connects a box over SSH or a
// cloud account; and where the servers keep their builds, on their own disks or in the team's bucket. A team's servers are its own: no other team's apps run on them. The list is read again a few
// seconds after each answer, so a server just installed shows as online without reloading the page; when the next is
// late or fails, the last one stays, and says that it is old. A removed server leaves the list,
// and what removing it said (what is left to run on it, when anything is) stays above the list. The forms (adding, installing,
// what a server takes) load after the list, which is what most visits are for, so the page keeps to its JavaScript
// budget (decision 0042). The page fills from the top, each part once all above it is there, so nothing on it jumps.

import type { Cloud, Edge, Server } from "@weft/sdk";
import { Card, Notice, Words } from "@weft/ui";
import { useCallback, useState } from "react";

import { later, useCodeOf } from "./later.tsx";
import { Coming, isIn, isOld, Old, useUnanswered } from "./old-answer.tsx";
import { Reveal } from "./reveal.tsx";
import { HygieneNote } from "./server-hygiene.tsx";
import { ServerRow } from "./server-row.tsx";
import { inTeam } from "./server-words.ts";
import { Shell } from "./session.tsx";
import { useOperation } from "./use-operation.ts";

const AddServer = later(() => import("./add-server.tsx").then((m) => m.AddServer));
const Clouds = later(() => import("./clouds.tsx").then((m) => m.Clouds), true);
const Storage = later(() => import("./storage.tsx").then((m) => m.Storage), true);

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
  // A part once drawn is never taken back.
  const [drawn, setDrawn] = useState({ list: false, rest: false });
  const servers = useOperation("servers.list", {}, EVERY_MS, { drawn: drawn.list });
  const clouds = useOperation("clouds.list", {}, EVERY_MS, { drawn: drawn.list });
  const edge = useOperation("edge.show", {}, EVERY_MS, { drawn: drawn.list });
  const storage = useOperation("storage.show", {}, undefined, { drawn: drawn.rest });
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
  const accounts = clouds.last?.data.length;
  const none = listed?.length === 0;
  const empty = none && accounts === 0;
  const formHere = useCodeOf(AddServer, none);
  const cloudsHere = useCodeOf(Clouds);
  const storageHere = useCodeOf(Storage);
  const cloudsIn = isIn(clouds, useUnanswered(clouds));
  const edgeIn = isIn(edge, useUnanswered(edge));
  const storageIn = isIn(storage, useUnanswered(storage));
  // A part is drawn for the first time once everything above it is there, so that nothing on screen is pushed down.
  // "No servers yet" stands under the form that opens by itself: it waits until it is known whether that opens.
  const listNow = isIn(servers, going) && !(none && (!cloudsIn || (empty && !formHere)));
  // The edge address stands under the cloud accounts, and only when there is one.
  const restNow = listNow && cloudsIn && cloudsHere && (!accounts || edgeIn);
  const list = drawn.list || listNow;
  const rest = drawn.rest || restNow;
  if (list !== drawn.list || rest !== drawn.rest) setDrawn({ list, rest });
  return (
    // The page's footer is not seen until all above it is there (`globals.css`).
    <div className="grid gap-6" data-coming={rest && storageHere && storageIn ? undefined : ""}>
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
        openAtFirst={empty && formHere}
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
      {/* Each record to change by hand has a line of its own. */}
      {said ? (
        <div className="whitespace-pre-line">
          <Notice>{said}</Notice>
        </div>
      ) : null}
      {list && (listed || servers.error) ? <Old of={going} what="This list is" reads="the servers" /> : null}
      {list && listed ? (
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
      {!list || (!listed && !servers.error) ? <Coming what="servers" slow={going.slow} /> : null}
      {list ? <Clouds read={clouds} edge={edge} above={[going]} onChanged={reload} /> : null}
      {rest ? <Storage read={storage} onChanged={storage.reload} /> : null}
    </div>
  );
}

export function ServersPage() {
  return <Shell page="Servers">{() => <Servers />}</Shell>;
}
