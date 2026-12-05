"use client";

// Destroy a server Weft made in a cloud account, after typing its id, as `weft servers destroy` does. Weft drains
// and retires it first, as the autoscaler does, and refuses while an app is still placed on it. What it said (any
// custom domain that still pointed at it) is shown above the list, where the row was.

import { call } from "@weft/sdk";
import { Confirm } from "@weft/ui";

import { destroyed } from "./server-words.ts";

export function DestroyServer({
  id,
  cloud,
  onDestroyed,
}: {
  id: string;
  cloud: string;
  onDestroyed: (said: string) => void;
}) {
  const destroy = async () => {
    onDestroyed(destroyed(await call("servers.destroy", { id })));
  };
  return (
    <div>
      <Confirm
        verb="Destroy"
        subject={id}
        title={`Destroy ${id}?`}
        consequence={`${cloud} deletes the server and everything on its disk. Weft refuses while an app is still placed there. This cannot be undone.`}
        action={destroy}
      />
    </div>
  );
}
