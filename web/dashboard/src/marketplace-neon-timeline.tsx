"use client";

// Interactive PITR / timeline / branch & clone preview for Self-Hosted Neon. Honest Phase 1 UX:
// scrubbing and branch naming are local preview only — no restore points are fetched, and no
// database is provisioned until Phase 2.

import { Badge, Button, RangeField, TextField } from "@weft/ui";
import { useState } from "react";

const HOURS = 24;
const TICKS = [0, 6, 12, 18, 24] as const;

function labelFor(hour: number): string {
  if (hour === 0) return "now − 24h";
  if (hour === HOURS) return "now";
  return `now − ${HOURS - hour}h`;
}

/** Tactile restore-point timeline and branch/clone preview — configuration only in Phase 1. */
export function NeonTimeline() {
  const [hour, setHour] = useState(18);
  const [branch, setBranch] = useState("preview-from-timeline");
  const restoreLabel = labelFor(hour);

  return (
    <section aria-labelledby="neon-timeline" className="grid gap-4">
      <div className="flex flex-wrap items-baseline gap-x-3 gap-y-2">
        <h2 id="neon-timeline" className="text-lg font-semibold tracking-tight">
          Point-in-time restore
        </h2>
        <Badge tone="neutral">Interactive preview</Badge>
      </div>
      <p className="max-w-prose text-sm text-muted-foreground">
        Scrub a restore point and name a branch. This is a configuration preview — Weft is not reading live WAL yet, and
        no clone runs until Phase 2 wires the agent runtime.
      </p>

      <div className="min-w-0 rounded-lg border border-border bg-card p-4 sm:p-5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="text-sm font-medium text-foreground">Timeline</p>
          <p className="font-mono text-xs text-muted-foreground" aria-live="polite">
            Selected: {restoreLabel}
          </p>
        </div>

        <div className="relative mt-6 mb-1">
          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-x-0 top-[1.85rem] h-1.5 overflow-hidden rounded-full bg-muted"
          >
            <div
              className="h-full rounded-full bg-accent/70 motion-safe:transition-[width] motion-safe:duration-150"
              style={{ width: `${(hour / HOURS) * 100}%` }}
            />
          </div>
          {TICKS.map((tick) => (
            <span
              key={tick}
              aria-hidden="true"
              className="pointer-events-none absolute top-[1.7rem] size-2.5 -translate-x-1/2 rounded-full border-2 border-border bg-card"
              style={{ left: `${(tick / HOURS) * 100}%` }}
            />
          ))}
          <RangeField
            name="restore_point"
            label="Restore point on the preview timeline"
            value={hour}
            min={0}
            max={HOURS}
            step={1}
            valueText={restoreLabel}
            onValueChange={setHour}
            className="relative z-10 [&_label]:sr-only"
            inputClassName="relative z-10 h-8 opacity-0"
          />
        </div>
        <div className="flex justify-between gap-1 text-[11px] text-muted-foreground" aria-hidden="true">
          {TICKS.map((tick) => (
            <span key={tick} className="font-mono">
              {labelFor(tick)}
            </span>
          ))}
        </div>

        <div className="mt-6 grid gap-4 border-t border-border pt-4 sm:grid-cols-2">
          <div className="grid gap-1">
            <TextField
              name="branch"
              label="Branch name"
              value={branch}
              onValueChange={setBranch}
              autoComplete="off"
              spellCheck={false}
              description="Phase 2 clones from the selected restore point into a branch with this name."
            />
          </div>
          <div className="grid gap-2 self-end">
            <Button type="button" variant="secondary" disabled aria-disabled="true">
              Clone at {restoreLabel}
            </Button>
            <p className="text-xs text-muted-foreground">
              Disabled until Phase 2 — no Postgres instance or WAL archive exists for this team yet.
            </p>
          </div>
        </div>
      </div>
    </section>
  );
}
