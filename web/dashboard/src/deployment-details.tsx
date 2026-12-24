"use client";

// The one line a deployment's row has to open, and all there is to read of it under it: what it runs, as its build
// found it (decision 0080), its run steps once it is done (decision 0224), and its build output (decision 0053). A
// build under way has its steps on a card of its own above the line. Read-only: what runs changes with the code, not
// here. Nothing under the line is read, nor its code fetched, before someone is about to open it: most visits never do.

import type { Deployment } from "@weft/sdk";

import { later } from "./later.tsx";
import { runningSummary } from "./running-words.ts";
import { BuildOutput, RunningList } from "./tab-code.ts";

export const DeployRunTimeline = later(
  () => import("./deploy-run-timeline.tsx").then((m) => m.DeployRunTimeline),
  true,
);

interface Props {
  /** The project's name. */
  readonly name: string;
  readonly deployment: Deployment;
  /** When the deployment was read, once that is old. */
  readonly oldSince: number | undefined;
  /** The paths production's background jobs go to, for production's row alone. */
  readonly jobs?: readonly string[];
  readonly open: boolean;
  readonly onOpen: (open: boolean) => void;
}

export function DeploymentDetails({ name, deployment, oldSince, jobs = [], open, onOpen }: Props) {
  const { running, status } = deployment;
  const done = status === "ready" || status === "failed";
  const words = running ? runningSummary(running, jobs.length > 0) : done ? "Run details" : "Build output";
  const preload = () => {
    BuildOutput.preload();
    if (running) RunningList.preload();
    if (done) DeployRunTimeline.preload();
  };
  return (
    <details className="text-sm" open={open} onToggle={(event) => onOpen(event.currentTarget.open)}>
      <summary
        className="w-fit cursor-pointer py-0.5 text-muted-foreground hover:text-foreground"
        onPointerEnter={preload}
        onFocus={preload}
      >
        {words}
      </summary>
      {open ? (
        <div className="mt-1 grid min-w-0 grid-cols-1 gap-2">
          {running ? <RunningList name={name} running={running} jobs={jobs} /> : null}
          {done ? (
            <DeployRunTimeline name={name} deployment={deployment} oldSince={oldSince} collapsible={false} />
          ) : null}
          <BuildOutput name={name} deployment={deployment} />
        </div>
      ) : null}
    </details>
  );
}
