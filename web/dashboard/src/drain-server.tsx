"use client";

// Drain a server, after typing its id, as `weft servers drain` does (decision 0071): it takes no new apps, and its apps
// move to the team's other servers one at a time, with no request failing. Nothing undoes a drain, so it asks first.
// What it said (the move it began, and any custom domain's record to change by hand) is shown above the list, and
// the row then names each move as it goes.

import { call } from "@weft/sdk";
import { Confirm } from "@weft/ui";

import { drained } from "./server-words.ts";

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
        consequence="It takes no new apps, and its apps move to your team's other servers one at a time, with no request failing. Weft refuses when its next app fits on no other server. A drain cannot be undone."
        action={drain}
      />
    </div>
  );
}
