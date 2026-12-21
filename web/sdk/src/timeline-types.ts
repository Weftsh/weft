/** `TimelineView`: a live multi-step run (decision 0194). */
export interface Timeline {
  /** `deploy` or `provision`. */
  readonly kind: string;
  readonly title: string;
  readonly steps: readonly TimelineStep[];
  readonly started_at: number;
  readonly finished_at?: number;
  /** Elapsed words frozen once finished: `"14s"`, `"1m 05s"`, `"2h 03m"`. */
  readonly elapsed: string;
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
