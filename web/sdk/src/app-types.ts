// What a deployment's app is doing, on the wire (decision 0097). Kept apart from `types.ts` so each file holds one part
// of the API.

/** `AppView`: what a deployment's app is doing, as the server serving it last said (decision 0097). */
export interface AppView {
  /** `idle`: nobody has opened it for a minute, and it freezes when its time is up; `frozen`: the next visit wakes it;
   * `failed`: its server stopped it, and `why` says why. */
  readonly state: "running" | "idle" | "frozen" | "waking" | "failed";
  readonly server: string;
  /** When someone last opened it, for an app that may freeze. */
  readonly last_visit?: number;
  /** How long it may go unvisited before it freezes; absent when it never freezes. */
  readonly freeze_after_seconds?: number;
  /** For an idle app, how long until it freezes. */
  readonly freezes_in_seconds?: number;
  /** For a failed app, why its server stopped it (decision 0185). */
  readonly why?: string;
  /** That it went over its memory in the last 24 hours, on any server serving it; its state is what it does now. */
  readonly over_memory?: OverMemory;
}

/** `OverMemoryView`: when an app last went over its memory, and how often in the last 24 hours. */
export interface OverMemory {
  readonly last: number;
  /** The limit it had then. */
  readonly limit_mb: number;
  readonly times: number;
}
