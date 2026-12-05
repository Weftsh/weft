"use client";

// Drain a server, after typing its id, as `weft servers drain` does (decision 0071): it takes no new apps, and its apps
// move to the team's other servers one at a time, with no request failing. What it said (the move it began, and any
// custom domain's record to change by hand) is shown above the list, and the row then names each move as it goes. A
// draining server can be stopped with one press, as `weft servers undrain` does: it takes apps again, and the move
// under way goes on to its end. Draining it again carries on, so stopping asks nothing first.

import { call } from "@weft/sdk";
import { Button, Confirm, Notice } from "@weft/ui";
import { useState } from "react";

import { drained, undrained } from "./server-words.ts";
import { asApiError } from "./use-operation.ts";

export function DrainServer({ id, onDrained }: { id: string; onDrained: (said: string) => void }) {
  const drain = async () => {
    onDrained(drained(await call("servers.drain", { id })));
  };
  return (
    <div>
      <Confirm
        verb="Drain"
        subject={id}
        title={`Drain ${id}?`}
        consequence="It takes no new apps, and its apps move to your team's other servers one at a time, with no request failing. Weft refuses when its next app fits on no other server. Stop draining it at any time: the apps already moved stay moved."
        action={drain}
      />
    </div>
  );
}

export function UndrainServer({ id, onUndrained }: { id: string; onUndrained: (said: string) => void }) {
  const [refused, setRefused] = useState<string>();
  const undrain = async () => {
    setRefused(undefined);
    try {
      onUndrained(undrained(await call("servers.undrain", { id })));
    } catch (thrown) {
      setRefused(asApiError(thrown).message);
    }
  };
  return (
    <div className="grid gap-2">
      <Button variant="secondary" onClick={undrain} aria-label={`Stop draining ${id}`}>
        {(state) => (state.pending ? "Stopping…" : "Stop draining")}
      </Button>
      {refused ? <Notice tone="error">{refused}</Notice> : null}
    </div>
  );
}
