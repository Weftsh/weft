"use client";

// Destroy a server Weft made in a cloud account, after typing its id, as `weft servers destroy` does. The dialog names
// the apps on it (and which have no other server), that the cloud VM and its disk go, any edge role, and how the
// account's server count changes. Weft refuses while an app is still placed on it. What it said (any custom domain
// that still pointed at it) is shown above the list, where the row was.

import { call, type Cloud, type Edge, type Server } from "@weft/sdk";
import { Confirm } from "@weft/ui";

import { destroyBilling, destroyConsequence, destroyInfra, edgeRole } from "./destroy-impact.ts";
import { HostedAppsImpact } from "./server-impact.tsx";
import { destroyed } from "./server-words.ts";

function Impact({
  server,
  peers,
  cloud,
  cloudAccount,
  edge,
}: {
  server: Server;
  peers: readonly Server[];
  cloud: string;
  cloudAccount?: Cloud;
  edge?: Edge;
}) {
  const role = edgeRole(edge, server.id);
  const infra = destroyInfra(cloud, role);
  return (
    <div className="grid gap-3 text-left">
      <HostedAppsImpact
        server={server}
        peers={peers}
        empty="Runs no apps right now."
        soleNote={(app) => (app.sole ? " — no other server hosts it; it will go offline" : " — also on another server")}
        soleWarning={(sole) => (
          <p className="font-medium text-danger">
            {sole.length === 1
              ? `${sole[0]} has no other server and will go offline.`
              : `${sole.join(", ")} have no other server and will go offline.`}
          </p>
        )}
      />
      <div className="grid gap-1">
        <p className="font-medium text-foreground">Infrastructure</p>
        {infra.map((line) => (
          <p key={line}>{line}</p>
        ))}
      </div>
      <div className="grid gap-1">
        <p className="font-medium text-foreground">Billing</p>
        <p>{destroyBilling(cloudAccount, server.id)}</p>
      </div>
    </div>
  );
}

export function DestroyServer({
  server,
  peers,
  cloud,
  cloudAccount,
  edge,
  onDestroyed,
}: {
  server: Server;
  peers: readonly Server[];
  cloud: string;
  cloudAccount?: Cloud;
  edge?: Edge;
  onDestroyed: (said: string) => void;
}) {
  const { id } = server;
  const destroy = async () => {
    onDestroyed(destroyed(await call("servers.destroy", { id })));
  };
  return (
    <Confirm
      verb="Destroy"
      subject={id}
      title={`Destroy ${id}?`}
      consequence={destroyConsequence(cloud)}
      details={<Impact server={server} peers={peers} cloud={cloud} cloudAccount={cloudAccount} edge={edge} />}
      triggerVariant="danger"
      confirmLabel="Destroy server"
      action={destroy}
    />
  );
}
