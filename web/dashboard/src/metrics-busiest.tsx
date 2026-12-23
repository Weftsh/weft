"use client";

// The period's busiest routes (decision 0099): a period total, a calm stacked share of the top routes plus "Other"
// (the router's `(other)` folded in), ranked rows with count and share, and a toggle for the full table of up to 50.
// The Metrics tab's range control is the only period switcher.

import type { FullMetrics } from "@weft/sdk";
import { Button, StackMeter } from "@weft/ui";
import { useState } from "react";

import { foldRoutes, routeShare, type FoldedRoute, type RouteCount } from "./metrics-bars.ts";
import { Path } from "./metrics-slowest.tsx";
import { count, latency } from "./metrics-words.ts";

/** Calm fills for the share stack: named routes step down, "Other" stays quieter. */
const SHARE_FILLS = [
  "bg-foreground/70",
  "bg-foreground/55",
  "bg-foreground/42",
  "bg-foreground/32",
  "bg-foreground/24",
  "bg-foreground/18",
] as const;
const OTHER_FILL = "bg-muted-foreground/35";

function asCounts(metrics: FullMetrics): RouteCount[] {
  return metrics.routes.map(({ route, totals }) => ({
    route,
    requests: totals.requests,
    clientErrors: totals.client_errors,
    serverErrors: totals.server_errors,
    p95: totals.p95_us,
  }));
}

function secondary(row: FoldedRoute): string {
  const parts = [
    row.clientErrors ? `${count(row.clientErrors)} 4xx` : "",
    row.serverErrors ? `${count(row.serverErrors)} 5xx` : "",
    row.requests ? `p95 ${latency(row.p95)}` : "",
  ].filter(Boolean);
  return parts.join(" · ");
}

function Ranked({ rows }: { rows: readonly FoldedRoute[] }) {
  return (
    <ol className="m-0 grid list-none gap-0 p-0">
      {rows.map((row, index) => (
        <li key={row.folded ? "other" : row.route} className="grid gap-0.5 border-t border-border px-4 py-2">
          <div className="flex min-w-0 items-baseline justify-between gap-3 text-sm">
            <p className="min-w-0 font-mono text-xs break-words">
              <span className="mr-2 tabular-nums text-muted-foreground">{index + 1}.</span>
              {row.folded ? row.route : <Path text={row.route} />}
            </p>
            <p className="shrink-0 tabular-nums">
              <span className="font-medium">{count(row.requests)}</span>
              <span className="text-muted-foreground"> · {routeShare(row.ofTotal)}</span>
            </p>
          </div>
          {secondary(row) ? <p className="pl-5 text-xs text-muted-foreground tabular-nums">{secondary(row)}</p> : null}
        </li>
      ))}
    </ol>
  );
}

function FullTable({ name, rows }: { name: string; rows: readonly FoldedRoute[] }) {
  return (
    <div
      tabIndex={0}
      role="region"
      aria-label={`${name}'s busiest routes, every route`}
      className="max-h-80 overflow-auto border-t border-border"
    >
      <table className="w-full text-right text-sm wrap-break-word tabular-nums">
        <thead className="sticky top-0 bg-card text-xs text-muted-foreground">
          <tr>
            {["Route", "Requests", "Share", "4xx", "5xx", "p95"].map((head) => (
              <th key={head} scope="col" className="px-3 py-2 font-medium first:text-left">
                {head}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.folded ? `other:${row.route}` : row.route} className="border-t border-border">
              <th scope="row" className="px-3 py-1 text-left font-mono text-xs font-normal break-words">
                {row.folded ? row.route : <Path text={row.route} />}
              </th>
              <td className="whitespace-nowrap px-3 py-1">{count(row.requests)}</td>
              <td className="whitespace-nowrap px-3 py-1">{routeShare(row.ofTotal)}</td>
              <td className="whitespace-nowrap px-3 py-1">{count(row.clientErrors)}</td>
              <td className="whitespace-nowrap px-3 py-1">{count(row.serverErrors)}</td>
              <td className="whitespace-nowrap px-3 py-1">{row.requests ? latency(row.p95) : "–"}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function Busiest({ name, metrics }: { name: string; metrics: FullMetrics }) {
  const [expanded, setExpanded] = useState(false);
  const folded = foldRoutes(asCounts(metrics));
  if (folded.all.length === 0) return null;
  const segments = folded.compact.map((row, index) => ({
    key: row.folded ? "other" : row.route,
    share: row.ofTotal,
    label: `${row.route}: ${count(row.requests)} (${routeShare(row.ofTotal)})`,
    className: row.folded ? OTHER_FILL : (SHARE_FILLS[index] ?? SHARE_FILLS.at(-1)),
  }));
  return (
    <section className="grid min-w-0 content-start rounded-lg border border-border bg-card">
      <div className="grid gap-2 px-4 py-3">
        <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
          <h3 className="text-sm font-semibold">Busiest routes</h3>
          <p className="text-xs tabular-nums text-muted-foreground">{count(folded.total)} requests in this period</p>
        </div>
        <StackMeter
          segments={segments}
          label={`${name}'s busiest routes by share of ${count(folded.total)} requests`}
        />
      </div>
      <div role="region" aria-label={`${name}'s busiest routes`}>
        <Ranked rows={folded.compact} />
      </div>
      {folded.all.length > folded.compact.filter((row) => !row.folded).length ? (
        <div className="border-t border-border px-4 py-2">
          <Button
            type="button"
            variant="link"
            className="text-muted-foreground"
            aria-expanded={expanded}
            onClick={() => setExpanded((open) => !open)}
          >
            {expanded ? "Hide full table" : `Show all ${folded.all.length} routes`}
          </Button>
        </div>
      ) : null}
      {expanded ? <FullTable name={name} rows={folded.all} /> : null}
    </section>
  );
}
