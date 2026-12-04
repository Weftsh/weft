// Background jobs on the wire (decision 0057). Kept apart from `types.ts` so each file holds one part of the API.

/** `LastDeliveryView`: how a job's last delivery went. */
export interface LastDelivery {
  /** When it was reported, or when its lease ran out with no report. */
  readonly at: number;
  /** Which attempt it was, from 1. */
  readonly attempt: number;
  /** The app's answer; absent if it did not answer. */
  readonly status?: number;
  /** Why no answer came. */
  readonly why?: string;
}

/** `JobView`: a job as `jobs.enqueue` answers and `jobs.list` lists it, never its payload, which is the app's data. */
export interface Job {
  readonly id: string;
  /** Where in production it is POSTed: `/api/email`. */
  readonly path: string;
  readonly state: "waiting" | "delivering" | "done" | "dead";
  /** The payload's size, in bytes. */
  readonly size: number;
  /** How many deliveries it has had, and may have at most. */
  readonly attempts: number;
  readonly max_attempts: number;
  readonly created_at: number;
  /** When it is next due while it waits, or when its delivery's lease ends while it is delivered. */
  readonly due?: number;
  /** When it was done, or died. */
  readonly settled_at?: number;
  readonly last?: LastDelivery;
}

/** `JobList`: a project's latest jobs, newest first. */
export interface JobList {
  readonly project: string;
  readonly jobs: readonly Job[];
}
