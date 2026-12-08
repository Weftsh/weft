// A background job in words, as `weft jobs list` says it (decision 0057): where it stands, when it is next due, how
// its last delivery went, how many deliveries it has had and its payload's size. Never the payload itself.

import type { Job } from "@weft/sdk";
import type { Tone } from "@weft/ui";

import { ago } from "./when.ts";

export interface JobSaid {
  /** A word for where it stands, and its badge's tone. */
  readonly state: string;
  readonly tone: Tone;
  /** What a person reads beside it, most telling first: "due in 1 hour", "answered 500, 2 minutes ago". */
  readonly details: readonly string[];
}

/** A payload's size as the CLI says it: "1 byte", "14 bytes", "2 KiB". */
export function size(bytes: number): string {
  if (bytes === 1) return "1 byte";
  if (bytes < 1024) return `${bytes} bytes`;
  return `${Math.ceil(bytes / 1024)} KiB`;
}

function standing(job: Job): { state: string; tone: Tone } {
  switch (job.state) {
    case "done":
      return { state: "Done", tone: "good" };
    case "dead":
      return { state: "Dead", tone: "bad" };
    case "delivering":
      return { state: "Delivering", tone: "busy" };
    case "waiting":
      // A job the app has failed waits out its backoff: say it is being tried again, not merely queued.
      return job.attempts > 0 ? { state: "Retrying", tone: "busy" } : { state: "Waiting", tone: "neutral" };
  }
}

/** When a waiting job is next due: "due in 1 hour", or "due now" for one its server is about to take. */
function next(job: Job, now: number): string | undefined {
  if (job.state !== "waiting" || job.due === undefined) return undefined;
  return job.due - now > 5_000 ? `due ${ago(job.due, now)}` : "due now";
}

/** How its last delivery went and when: "answered 200, just now", "no answer: connection refused, 1 minute ago". */
function last(job: Job, now: number): string | undefined {
  if (!job.last) return undefined;
  const outcome =
    job.last.status === undefined ? `no answer: ${job.last.why ?? "none came"}` : `answered ${job.last.status}`;
  return `${outcome}, ${ago(job.last.at, now)}`;
}

/** How many deliveries it has had: of how many at most while more may come, and simply how many once settled. */
function deliveries(job: Job): string {
  const settled = job.state === "done" || job.state === "dead";
  const most = settled ? job.attempts : job.max_attempts;
  const count = settled ? `${job.attempts}` : `${job.attempts} of ${job.max_attempts}`;
  return `${count} ${most === 1 ? "delivery" : "deliveries"}`;
}

/** `job` in words, as of `now`. A job with no payload says nothing of its size. */
export function jobSaid(job: Job, now = Date.now()): JobSaid {
  const payload = job.size > 0 ? size(job.size) : undefined;
  const details = [next(job, now), last(job, now), deliveries(job), payload].filter((said) => said !== undefined);
  return { ...standing(job), details };
}
