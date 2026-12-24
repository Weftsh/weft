"use client";

// Collapsible Live Run Timeline: discrete steps with connected nodes, live elapsed while running,
// frozen (or omitted) elapsed once terminal, retry sub-branch that collapses to a `↻ N` pill, and
// raw logs one click away. Flush hairline surface inside the row — never a nested Card. Never
// shows percentage bars.

import { Badge, Button, cx } from "@weft/ui";
import { useEffect, useId, useState, type ReactNode } from "react";

import {
  displayElapsed,
  withoutEnvChips,
  type RunTimelineView,
  type StepState,
  type TimelineStepView,
} from "./run-timeline.ts";

/** How long the run has taken: counting up while it runs, up to `oldSince` once what is known of it is that old. */
function useElapsed(
  startedAt: number,
  endedAt: number | undefined,
  running: boolean,
  oldSince: number | undefined,
): string | undefined {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!running || oldSince !== undefined) return;
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [running, startedAt, oldSince]);
  return displayElapsed(startedAt, endedAt, running, oldSince ?? now);
}

function StateIcon({ state }: { state: RunTimelineView["state"] }) {
  if (state === "running") {
    return (
      <span
        aria-hidden="true"
        className="size-3.5 shrink-0 animate-spin rounded-full border-2 border-busy border-t-transparent motion-reduce:animate-none"
      />
    );
  }
  if (state === "failed") {
    return <span aria-hidden="true" className="size-2.5 shrink-0 rounded-full bg-danger" />;
  }
  return <span aria-hidden="true" className="size-2.5 shrink-0 rounded-full bg-good" />;
}

function nodeClass(state: StepState): string {
  switch (state) {
    case "pending":
      return "border-border bg-card";
    case "active":
      return "border-busy bg-busy/15 animate-pulse motion-reduce:animate-none";
    case "complete":
      return "border-good bg-good";
    case "failed":
      return "border-danger bg-danger";
    default: {
      const _exhaustive: never = state;
      return _exhaustive;
    }
  }
}

function StepNode({ step, last }: { step: TimelineStepView; last: boolean }) {
  return (
    <li className="relative grid grid-cols-[1.25rem_minmax(0,1fr)] gap-x-3 pb-4 last:pb-0">
      {!last ? (
        <span aria-hidden="true" className="absolute top-3 left-[0.5625rem] h-[calc(100%-0.25rem)] w-px bg-border" />
      ) : null}
      <span
        aria-hidden="true"
        className={cx("relative z-10 mt-0.5 size-2.5 rounded-full border-2", nodeClass(step.state))}
      />
      <div className="min-w-0 grid gap-0.5">
        <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm font-medium text-foreground">
          <span>{step.name}</span>
          {step.state === "complete" && step.retryCount > 0 ? (
            <Badge tone="busy" aria-label={`Retried ${step.retryCount} time${step.retryCount === 1 ? "" : "s"}`}>
              ↻ {step.retryCount}
            </Badge>
          ) : null}
          {step.state === "failed" ? <Badge tone="bad">Failed</Badge> : null}
        </p>
        {step.state === "active" && step.subStatus ? <p className="text-xs text-busy">{step.subStatus}</p> : null}
        {step.retry ? (
          <div className="mt-1 ml-1 border-l-2 border-busy/40 pl-3">
            <p className="text-xs text-busy">
              Retry {step.retry.attempt}
              {step.retry.reason ? `: ${step.retry.reason}` : ""}
            </p>
          </div>
        ) : null}
      </div>
    </li>
  );
}

function Steps({
  timeline,
  onOpenLogs,
  logsSlot,
}: {
  readonly timeline: RunTimelineView;
  readonly onOpenLogs?: () => void;
  readonly logsSlot?: ReactNode;
}) {
  return (
    <>
      <ol aria-label="Run steps" className="min-w-0">
        {timeline.steps.map((step, i) => (
          <StepNode key={step.id} step={step} last={i === timeline.steps.length - 1} />
        ))}
      </ol>
      {onOpenLogs ? (
        <Button
          type="button"
          variant="link"
          size="sm"
          className="mt-2 px-0"
          onClick={(event) => {
            event.stopPropagation();
            onOpenLogs();
          }}
        >
          Raw logs
        </Button>
      ) : null}
      {logsSlot ? (
        <details className="mt-2 text-sm">
          <summary className="cursor-pointer py-0.5 text-muted-foreground hover:text-foreground">Raw logs</summary>
          <div className="mt-2 min-w-0">{logsSlot}</div>
        </details>
      ) : null}
    </>
  );
}

/** Single hairline surface inside a deployment / server row — no nested Card padding. */
const SURFACE = "min-w-0 overflow-hidden rounded-md border border-border bg-muted/40 px-3 py-2.5 dark:bg-muted/25";

export function LiveRunTimelineCard({
  timeline,
  oldSince,
  onOpenLogs,
  defaultOpen = false,
  /** When false, steps show at once (finished "Run details") with no nested Details toggle. */
  collapsible = true,
  logsSlot,
}: {
  readonly timeline: RunTimelineView;
  /** When the run was read, once that is old: whether it still runs is not known. */
  readonly oldSince: number | undefined;
  /** Opens the raw build / install log (Build output, What it ran, …). */
  readonly onOpenLogs?: () => void;
  readonly defaultOpen?: boolean;
  readonly collapsible?: boolean;
  /** Optional inline logs under the expanded timeline (details already on the page). */
  readonly logsSlot?: ReactNode;
}) {
  const panelId = useId();
  const [open, setOpen] = useState(defaultOpen || !collapsible);
  const running = timeline.state === "running";
  const elapsed = useElapsed(timeline.startedAt, timeline.finishedAt, running, oldSince);
  const chips = withoutEnvChips(timeline.chips);

  if (!collapsible) {
    return (
      <div data-live-run-timeline={timeline.kind} data-surface="hairline" className={SURFACE}>
        {elapsed ? (
          <p
            className="mb-2 font-mono text-xs tabular-nums text-muted-foreground"
            data-elapsed="frozen"
            aria-live="off"
          >
            {elapsed}
          </p>
        ) : null}
        <Steps timeline={timeline} onOpenLogs={onOpenLogs} logsSlot={logsSlot} />
      </div>
    );
  }

  return (
    <div data-live-run-timeline={timeline.kind} data-surface="hairline" className={SURFACE}>
      <Button
        type="button"
        variant="ghost"
        className="flex h-auto w-full min-w-0 items-center gap-3 px-0 py-0.5 text-left font-normal"
        aria-expanded={open}
        aria-controls={panelId}
        onClick={() => setOpen((was) => !was)}
      >
        <StateIcon state={timeline.state} />
        <span className="grid min-w-0 flex-1 gap-0.5">
          <span
            className={cx(
              "flex min-w-0 items-baseline gap-x-2",
              // A branch may be any length, so it is cut off; a server's title is a step's short name, read whole.
              timeline.kind === "deploy" ? "flex-nowrap overflow-hidden" : "flex-wrap",
            )}
          >
            <span
              className={cx(
                "text-sm font-semibold text-foreground",
                timeline.kind === "deploy" && "truncate font-mono",
              )}
            >
              {timeline.title}
            </span>
            <span className="shrink-0 text-xs text-muted-foreground">
              Step {timeline.stepOf} of {timeline.stepTotal}
            </span>
            {elapsed ? (
              <span
                className="shrink-0 font-mono text-xs tabular-nums text-muted-foreground"
                data-elapsed={running && oldSince === undefined ? "live" : "frozen"}
                aria-live="polite"
              >
                {elapsed}
              </span>
            ) : null}
          </span>
          {chips.length ? (
            <span className="flex flex-wrap gap-1.5">
              {chips.map((chip) => (
                <Badge key={chip}>{chip}</Badge>
              ))}
            </span>
          ) : null}
        </span>
        <span className="shrink-0 text-xs text-muted-foreground">{open ? "Hide" : "Details"}</span>
      </Button>

      <div
        id={panelId}
        role="region"
        // `inert` when collapsed: descendants stay out of the a11y tree and are not focusable
        // (axe `aria-hidden-focus` fails on a Raw logs button under `aria-hidden`).
        inert={!open ? true : undefined}
        className={cx(
          "grid transition-[grid-template-rows,opacity] duration-200 ease-out motion-reduce:transition-none",
          open ? "mt-3 grid-rows-[1fr] opacity-100" : "grid-rows-[0fr] opacity-0",
        )}
      >
        <div className="min-h-0 overflow-hidden">
          <Steps timeline={timeline} onOpenLogs={onOpenLogs} logsSlot={logsSlot} />
        </div>
      </div>
    </div>
  );
}
