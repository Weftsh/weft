"use client";

// The team's own bucket on the Team page's Storage tab (/team/?tab=storage), for a member who looks for it among the
// team's settings rather than under its servers: the same section the Servers page has (storage.tsx), so connecting,
// viewing and disconnecting a bucket works there exactly as it does here, as connecting a cloud account's key does.
// The Servers page keeps its own, and both read the same answer (`storage.show`).

import { Storage } from "./storage.tsx";
import { useOperation } from "./use-operation.ts";

export function TeamStorage() {
  const read = useOperation("storage.show", {});
  return <Storage read={read} onChanged={read.reload} />;
}
