"use client";

// What a deployment runs, as its build found it (decision 0080): one line at a glance on its row, each thing a click
// away. Production's also says where the app's background jobs go, which the Jobs tab lists. Read-only: what runs
// changes with the code, not here. The list's code comes when it is about to be opened (`tab-code.ts`).

import type { Running } from "@weft/sdk";
import { useState } from "react";

import { runningSummary } from "./running-words.ts";
import { RunningList } from "./tab-code.ts";

interface Props {
  /** The project's name. */
  readonly name: string;
  readonly running: Running;
  /** The paths production's background jobs go to, for production's row alone. */
  readonly jobs?: readonly string[];
}

export function WhatItRuns({ name, running, jobs = [] }: Props) {
  const [open, setOpen] = useState(false);
  return (
    <details className="text-sm" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary
        className="w-fit cursor-pointer text-muted-foreground hover:text-foreground"
        onPointerEnter={RunningList.preload}
        onFocus={RunningList.preload}
      >
        {runningSummary(running, jobs.length > 0)}
      </summary>
      {open ? <RunningList name={name} running={running} jobs={jobs} /> : null}
    </details>
  );
}
