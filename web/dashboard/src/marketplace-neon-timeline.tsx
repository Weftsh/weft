"use client";

// Interactive PITR / timeline / branch & clone preview for Self-Hosted Neon. Honest Phase 1 UX:
// scrubbing and branch naming are local preview only — no restore points are fetched, and no
// database is provisioned until the runtime lands.

import { Badge, Button, RangeField, TextField } from "@weft/ui";
import { useState } from "react";

const HOURS = 24;
const TICKS = [0, 6, 12, 18, 24] as const;

function labelFor(hour: number): string {
  if (hour === 0) return "now − 24h";
  if (hour === HOURS) return "now";
  return `now − ${HOURS - hour}h`;
}

function shortLabel(hour: number): string {
  if (hour === 0) return "−24h";
  if (hour === HOURS) return "now";
  return `−${HOURS - hour}h`;
}

/** Tactile restore-point timeline and branch/clone preview — configuration only until Neon is live. */
export function NeonTimeline() {
  const [hour, setHour] = useState(18);
  const [branch, setBranch] = useState("preview-from-timeline");
  const restoreLabel = labelFor(hour);
  const pct = (hour / HOURS) * 100;

  return (
    <section aria-labelledby="neon-timeline" className="grid gap-4">
      <div className="flex flex-wrap items-baseline gap-x-3 gap-y-2">
        <h2 id="neon-timeline" className="text-lg font-semibold tracking-tight">
          Point-in-time restore
        </h2>
        <Badge tone="neutral">Interactive preview</Badge>
      </div>
      <p className="max-w-prose text-sm text-muted-foreground">
        Try scrubbing a restore point and naming a branch. Live restore points activate once Self-Hosted Neon launches.
      </p>

      <div className="min-w-0 rounded-lg border border-border bg-card p-4 sm:p-5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="text-sm font-medium text-foreground">Timeline</p>
          <p className="font-mono text-xs text-muted-foreground" aria-live="polite">
            Selected: {restoreLabel}
          </p>
        </div>

        {/* Native RangeField thumb stays visible (never opacity-0). Filled progress sits behind the
            input, vertically centered on the same h-8 hit target; focus-visible rings the input. */}
        <div className="relative mt-5 has-[:focus-visible]:rounded-md has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-ring has-[:focus-visible]:ring-offset-2 has-[:focus-visible]:ring-offset-card">
          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-x-0 top-1/2 h-1.5 -translate-y-1/2 overflow-hidden rounded-full bg-muted"
          >
            <div
              className="h-full rounded-full bg-accent/70 motion-safe:transition-[width] motion-safe:duration-150"
              style={{ width: `${pct}%` }}
            />
          </div>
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
            inputClassName="h-8 cursor-pointer"
          />
        </div>
        <div className="mt-1 flex justify-between gap-1 text-xs text-muted-foreground" aria-hidden="true">
          {TICKS.map((tick) => (
            <span key={tick} className="font-mono">
              <span className="sm:hidden">{shortLabel(tick)}</span>
              <span className="hidden sm:inline">{labelFor(tick)}</span>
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
              description="Cloning from the selected restore point uses this branch name once Neon is live."
            />
          </div>
          <div className="grid gap-2 self-end">
            <Button type="button" variant="secondary" disabled aria-disabled="true">
              Clone at {restoreLabel}
            </Button>
            <p className="text-xs text-muted-foreground">
              Preview only — connect a live Self-Hosted Neon database to clone branches.
            </p>
          </div>
        </div>
      </div>
    </section>
  );
}
