/** `TimelineView`: a live multi-step run (decision 0224). */
export interface Timeline {
  /** `deploy` or `provision`. */
  readonly kind: string;
  readonly title: string;
  readonly steps: readonly TimelineStep[];
  readonly started_at: number;
  readonly finished_at?: number;
  /** Elapsed while running, or frozen once `finished_at` is known. Omitted when a terminal run has no completion time. */
  readonly elapsed?: string;
  readonly chips?: readonly string[];
  /** 0-based index of the active step, or the last completed/failed one. */
  readonly current_index: number;
}

/** `TimelineStepView` */
export interface TimelineStep {
  readonly id: string;
  readonly name: string;
  /** `pending`, `active`, `complete`, or `failed`. */
  readonly state: string;
  readonly sub_status?: string;
  /** For the ↻ N pill after a self-heal; omitted when zero. */
  readonly retry_count?: number;
  readonly retry?: { readonly reason: string; readonly attempt: number };
}
