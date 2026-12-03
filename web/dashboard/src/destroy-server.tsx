"use client";

// Destroy a server Weft made in a cloud account, after typing its id, as `weft servers destroy` does. Weft drains
// and retires it first, as the autoscaler does, and refuses while an app is still placed on it.

import { call } from "@weft/sdk";
import { Confirm } from "@weft/ui";

export function DestroyServer({ id, cloud, onDestroyed }: { id: string; cloud: string; onDestroyed: () => void }) {
  const destroy = async () => {
    await call("servers.destroy", { id });
    onDestroyed();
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
