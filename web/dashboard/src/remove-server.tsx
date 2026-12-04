"use client";

// Remove a server Weft did not make, after typing its id, as `weft servers remove` does (decision 0063). Weft refuses
// while an app runs on it; otherwise it takes itself off the server over SSH, forgets the key it made to reach it and
// answers its agent no more. What it said, what is left to run there included, is shown above the list, where the
// row was.

import { call } from "@weft/sdk";
import { Confirm } from "@weft/ui";

import { removed } from "./server-words.ts";

export function RemoveServer({ id, onRemoved }: { id: string; onRemoved: (said: string) => void }) {
  const remove = async () => {
    onRemoved(removed(await call("servers.remove", { id })));
  };
  return (
    <div>
      <Confirm
        verb="Remove"
        subject={id}
        title={`Remove ${id}?`}
        consequence="Weft takes itself off the server (its agent, its router, every app and all they kept), forgets the key it made to reach it, and answers its agent no more. Weft refuses while an app runs on it."
        action={remove}
      />
    </div>
  );
}
