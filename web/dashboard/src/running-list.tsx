"use client";

// Each thing a deployment runs, in full (decision 0080): drawn once someone opens "Runs …" on its row, so its code
// comes then, not with the page (`tab-code.ts`).

import type { Running } from "@weft/sdk";
import { Words } from "@weft/ui";

import { projectHref } from "./links.ts";
import { jobsLine, runningLines } from "./running-lines.ts";

interface Props {
  /** The project's name. */
  readonly name: string;
  readonly running: Running;
  /** The paths production's background jobs go to, for production's row alone. */
  readonly jobs: readonly string[];
}

export function RunningList({ name, running, jobs }: Props) {
  return (
    <ul aria-label="What it runs" className="mt-1 grid list-disc gap-0.5 break-words pl-5 text-muted-foreground">
      {runningLines(running).map((line) => (
        <li key={line}>
          <Words text={line} />
        </li>
      ))}
      {jobs.length ? (
        <li>
          <Words text={jobsLine(jobs)} />{" "}
          <a href={projectHref(name, "jobs")} className="font-medium text-accent underline-offset-4 hover:underline">
            See jobs
          </a>
        </li>
      ) : null}
    </ul>
  );
}
