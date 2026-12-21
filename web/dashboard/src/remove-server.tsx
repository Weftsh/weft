"use client";

// Remove a server Weft did not make, after typing its id, as `weft servers remove` does (decision 0063). Weft refuses
// while an app runs on it; otherwise it takes itself off the server over SSH, forgets the key it made to reach it and
// answers its agent no more. The underlying machine stays: only Weft's install and key go. What it said, what is left
// to run there included, is shown above the list, where the row was.

import { call, type Server } from "@weft/sdk";
import { Confirm } from "@weft/ui";

import { HostedAppsImpact } from "./server-impact.tsx";
import { removed } from "./server-words.ts";

function Impact({ server, peers }: { server: Server; peers: readonly Server[] }) {
  return (
    <div className="grid gap-3 text-left">
      <HostedAppsImpact
        server={server}
        peers={peers}
        empty="Runs no apps right now."
        soleNote={(app) =>
          app.sole ? " — no other server hosts it; Weft refuses until it is drained" : " — also on another server"
        }
        soleWarning={(sole) => (
          <p className="font-medium text-danger">
            Drain it first: Weft refuses while an app still runs here
            {sole.length === 1
              ? `, and ${sole[0]} has no other server.`
              : `, and ${sole.join(", ")} have no other server.`}
          </p>
        )}
      />
      <div className="grid gap-1">
        <p className="font-medium text-foreground">Infrastructure</p>
        <p>
          Weft takes itself off this server (its agent, its router, every app and all they kept) and forgets the SSH key
          it made to reach it. The underlying machine is yours: Weft does not delete the VM or its disk.
        </p>
      </div>
      <div className="grid gap-1">
        <p className="font-medium text-foreground">Billing</p>
        <p>Your team&apos;s Weft server count goes down by one. Any cloud bill for this machine is unchanged.</p>
      </div>
    </div>
  );
}

export function RemoveServer({
  server,
  peers,
  onRemoved,
}: {
  server: Server;
  peers: readonly Server[];
  onRemoved: (said: string) => void;
}) {
  const { id } = server;
  const remove = async () => {
    onRemoved(removed(await call("servers.remove", { id })));
  };
  return (
    <Confirm
      verb="Remove"
      subject={id}
      title={`Remove ${id}?`}
      consequence="Weft takes itself off the server (its agent, its router, every app and all they kept), forgets the key it made to reach it, and answers its agent no more. Weft refuses while an app runs on it. The machine itself stays."
      details={<Impact server={server} peers={peers} />}
      triggerVariant="danger"
      action={remove}
    />
  );
}
