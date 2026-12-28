"use client";

// Drain a server, after typing its id, as `weft servers drain` does (decision 0071): it takes no new apps, and its apps
// move to the team's other servers one at a time, with no request failing. The dialog names which apps move. What it
// said (the move it began, and any custom domain's record to change by hand) is shown above the list, and the row then
// names each move as it goes. A draining server can be stopped with one press, as `weft servers undrain` does: it takes
// apps again, and the move under way goes on to its end. Draining it again carries on, so stopping asks nothing first.

import { call, type Server } from "@weft/sdk";
import { Button, Confirm, Notice } from "@weft/ui";
import { useState } from "react";

import { asApiError } from "./api-error.ts";
import { MovingAppsImpact } from "./server-impact.tsx";
import { drained, undrained } from "./server-words.ts";

function Impact({ server, peers }: { server: Server; peers: readonly Server[] }) {
  return (
    <div className="grid gap-3 text-left">
      <div className="grid gap-1">
        <p className="font-medium text-foreground">What draining does</p>
        <p>
          {server.id} takes no new apps. Each app below moves to another of your team&apos;s servers one at a time, with
          no request failing. Weft refuses when an app was deployed from a folder and your team&apos;s bucket does not
          hold its build, or when its next app fits on no other server. Stop draining at any time: apps already moved
          stay moved.
        </p>
      </div>
      <MovingAppsImpact server={server} peers={peers} />
    </div>
  );
}

export function DrainServer({
  server,
  peers,
  onDrained,
}: {
  server: Server;
  peers: readonly Server[];
  onDrained: (said: string) => void;
}) {
  const { id } = server;
  const drain = async () => {
    onDrained(drained(await call("servers.drain", { id })));
  };
  return (
    <Confirm
      verb="Drain"
      subject={id}
      title={`Drain ${id}?`}
      consequence="It takes no new apps, and its apps move to your team's other servers one at a time, with no request failing. Weft refuses when an app was deployed from a folder and your team's bucket does not hold its build, or when its next app fits on no other server. Stop draining it at any time: the apps already moved stay moved."
      details={<Impact server={server} peers={peers} />}
      action={drain}
    />
  );
}

export function UndrainServer({ id, onUndrained }: { id: string; onUndrained: (said: string) => void }) {
  const [refused, setRefused] = useState<string>();
  const [pending, setPending] = useState(false);
  const undrain = async () => {
    setRefused(undefined);
    setPending(true);
    try {
      onUndrained(undrained(await call("servers.undrain", { id })));
    } catch (thrown) {
      setRefused(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  };
  return (
    <div className="grid gap-2">
      <Button
        variant="secondary"
        onClick={undrain}
        aria-label={pending ? `Stopping… the drain of ${id}` : `Stop draining ${id}`}
      >
        {pending ? "Stopping…" : "Stop draining"}
      </Button>
      {refused ? <Notice tone="error">{refused}</Notice> : null}
    </div>
  );
}
