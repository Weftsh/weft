// A form that saves what it was filled with starts only from an answer this page was given itself, never from one kept
// from an earlier visit (decision 0263): it would write back, as it is saved, what somebody changed since. So each names
// the read it starts from, in its own file, and the lint refuses one that does not (web/eslint.config.mjs).

import type { SessionOperationId } from "@weft/sdk";
import { useState, useSyncExternalStore, type ComponentType } from "react";

import { answered, whenAnswered } from "./answered.ts";

/** Whether the page has its own answer to `id`. */
export function useAnswered(id: SessionOperationId): boolean {
  return useSyncExternalStore(
    whenAnswered,
    () => answered(id),
    () => false,
  );
}

/** `Form`, there once the page has its own answer to `id`, and from then on, whatever is read again after. */
export function startsFrom<P extends object>(id: SessionOperationId, Form: ComponentType<P>): ComponentType<P> {
  return function Started(props: P) {
    const now = useAnswered(id);
    const [begun, setBegun] = useState(now);
    if (now && !begun) setBegun(true);
    if (now || begun) return <Form {...props} />;
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Asking how it is set now…
      </p>
    );
  };
}
