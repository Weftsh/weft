"use client";

// One server on the servers page. What it is and whether it is up; where it is (its host, or the cloud account
// Weft made it in) and its agent; a bar of the memory its apps set aside, which says so when no other app fits,
// the first thing to look at when a deploy waits for a server; the apps it runs; and what it takes, in one line,
// changed only when asked for. A server not installed yet shows how to install it instead; one installed over SSH,
// or whose key was revoked, the key Weft holds for it (decision 0070); one Weft made in a cloud account can be
// destroyed, and any other removed (decision 0063).

import type { Server, ServerInstalled } from "@weft/sdk";
import { Badge, Button, cx, type Tone } from "@weft/ui";
import { useState } from "react";

import { projectHref } from "./links.ts";
import { later } from "./later.tsx";
import { roomOn, takes, type Room } from "./server-words.ts";
import { ago, at } from "./when.ts";

// The forms load after the list (see servers-page.tsx).
const InstallServer = later(() =>
  import("./install-server.tsx").then((m) => m.InstallServer),
);
const Installed = later(() =>
  import("./install-server.tsx").then((m) => m.Installed),
);
const Takes = later(() => import("./server-takes.tsx").then((m) => m.Takes));
const DestroyServer = later(() =>
  import("./destroy-server.tsx").then((m) => m.DestroyServer),
);
const RemoveServer = later(() =>
  import("./remove-server.tsx").then((m) => m.RemoveServer),
);
const SshKey = later(() => import("./ssh-key.tsx").then((m) => m.SshKey));

const TONES: Record<string, Tone> = {
  online: "good",
  offline: "bad",
  provisioning: "busy",
  draining: "busy",
};

/** When the server was last heard of, in the words its state calls for. */
function seen(server: Server): string {
  if (server.status === "not installed")
    return `connected ${ago(server.first_seen)}`;
  if (server.status === "provisioning") return `made ${ago(server.first_seen)}`;
  return `last called ${ago(server.last_seen)}`;
}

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
            className={cx(
              "h-full rounded-full",
              room.full ? "bg-busy" : "bg-foreground/60",
            )}
            style={{
              width: `${Math.max(room.used * 100, room.used > 0 ? 2 : 0)}%`,
            }}
          />
        </div>
      ) : null}
      <p className="text-xs text-muted-foreground">
        {room.text}
        {room.full ? (
          <span className="font-medium text-busy">
            {" "}
            · full: new apps wait for another server
          </span>
        ) : null}
      </p>
    </div>
  );
}

function Apps({ apps }: { apps: readonly string[] }) {
  return (
    <p className="flex flex-wrap items-baseline gap-x-3 gap-y-1 text-sm">
      <span className="text-muted-foreground">
        {apps.length ? "Runs" : "Runs nothing yet"}
      </span>
      {apps.map((app) => (
        <a
          key={app}
          href={projectHref(app.replace(/ previews$/, ""))}
          className="font-mono text-accent hover:underline"
        >
          {app}
        </a>
      ))}
    </p>
  );
}

function What({
  server,
  onChanged,
}: {
  server: Server;
  onChanged: () => void;
}) {
  const [changing, setChanging] = useState(false);
  const labels = server.labels ?? [];
  return (
    <div className="grid gap-2">
      <p className="flex flex-wrap items-center gap-x-3 text-sm text-muted-foreground">
        {takes(labels)}
        <Button
          variant="link"
          aria-expanded={changing}
          aria-label={`Change what ${server.id} takes`}
          onClick={() => setChanging(!changing)}
        >
          {changing ? "Done" : "Change"}
        </Button>
      </p>
      {changing ? <Takes server={server} onSaved={onChanged} /> : null}
    </div>
  );
}

interface RowProps {
  server: Server;
  cloud?: string | undefined;
  onChanged: () => void;
  onRemoved: (said: string) => void;
}

export function ServerRow({ server, cloud, onChanged, onRemoved }: RowProps) {
  const [installed, setInstalled] = useState<ServerInstalled>();
  const room = roomOn(server);
  const where = cloud ? `Made in ${server.host ?? cloud}` : server.host;
  const agent =
    server.agent_version !== "-" ? `agent ${server.agent_version}` : undefined;
  const running =
    server.status !== "not installed" && server.status !== "provisioning";
  return (
    <li aria-label={server.id} className="grid gap-3 px-4 py-4">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="grid min-w-0 gap-0.5">
          <p className="flex flex-wrap items-center gap-2">
            <span className="break-all font-mono text-sm font-medium">
              {server.id}
            </span>
            <Badge tone={TONES[server.status] ?? "neutral"}>
              {server.status}
            </Badge>
          </p>
          {where || agent ? (
            <p className="break-all text-xs text-muted-foreground">
              {[where, agent].filter(Boolean).join(" · ")}
            </p>
          ) : null}
        </div>
        <span
          className="text-xs text-muted-foreground"
          title={at(server.last_seen)}
        >
          {seen(server)}
        </span>
      </div>
      {room ? <Memory room={room} /> : null}
      {running ? <Apps apps={server.apps ?? []} /> : null}
      {installed ? <Installed installed={installed} /> : null}
      {server.add_key ? (
        <InstallServer
          id={server.id}
          user={server.host?.split("@")[0]}
          addKey={server.add_key}
          onInstalled={(done) => {
            setInstalled(done);
            onChanged();
          }}
        />
      ) : null}
      {server.labels?.length ? (
        <What server={server} onChanged={onChanged} />
      ) : null}
      {/* Not installed yet, the install above says how to add the key: only then is there something to say of it. */}
      {server.ssh_key === "revoked" ||
      (server.ssh_key === "held" && !server.add_key) ? (
        <SshKey server={server} onChanged={onChanged} />
      ) : null}
      {cloud ? (
        <DestroyServer id={server.id} cloud={cloud} onDestroyed={onRemoved} />
      ) : (
        <RemoveServer id={server.id} onRemoved={onRemoved} />
      )}
    </li>
  );
}
