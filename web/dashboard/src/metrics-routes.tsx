"use client";

// Below the charts, what each server's router kept of the period (decision 0099): the routes that took the most
// requests, an id in a path made `:id` so a route is one line however many records it serves, and the slowest
// requests, each by its path alone, never its query. A server that did not answer is named, and left out.

import type { FullMetrics } from "@weft/sdk";
import { cx, Notice } from "@weft/ui";
import type { ReactNode } from "react";

import { count, latency, stamp } from "./metrics-words.ts";
import type { Missing } from "./use-full-metrics.ts";
import { useNow } from "./use-now.ts";

function Card({
  title,
  label,
  heads,
  children,
}: {
  title: string;
  label: string;
  heads: readonly string[];
  children: ReactNode;
}) {
  return (
    <section className="grid min-w-0 content-start rounded-lg border border-border bg-card">
      <h3 className="px-4 py-2 text-sm font-semibold">{title}</h3>
      <div tabIndex={0} role="region" aria-label={label} className="max-h-80 overflow-auto border-t border-border">
        <table className="w-full text-right text-sm tabular-nums">
          <thead className="sticky top-0 bg-card text-xs text-muted-foreground">
            <tr>
              {heads.map((head) => (
                <th key={head} scope="col" className="px-3 py-2 font-medium first:text-left">
                  {head}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>{children}</tbody>
        </table>
      </div>
    </section>
  );
}

const cell = "whitespace-nowrap px-3 py-1";
const path = "px-3 py-1 text-left font-mono text-xs font-normal break-words";

/** A path that breaks only after a slash, where a narrow screen needs it to. */
function Path({ text }: { text: string }) {
  const parts = text.split("/");
  return parts.map((part, index) => (
    <span key={index}>
      {index > 0 ? "/" : null}
      {part}
      {index < parts.length - 1 ? <wbr /> : null}
    </span>
  ));
}

function Routes({ name, metrics }: { name: string; metrics: FullMetrics }) {
  return (
    <Card title="Busiest routes" label={`${name}'s busiest routes`} heads={["Route", "Requests", "4xx", "5xx", "p95"]}>
      {metrics.routes.map(({ route, totals }) => (
        <tr key={route} className="border-t border-border">
          <th scope="row" className={path}>
            <Path text={route} />
          </th>
          <td className={cell}>{count(totals.requests)}</td>
          <td className={cell}>{count(totals.client_errors)}</td>
          <td className={cell}>{count(totals.server_errors)}</td>
          <td className={cell}>{latency(totals.p95_us)}</td>
        </tr>
      ))}
    </Card>
  );
}

function Slowest({ name, metrics }: { name: string; metrics: FullMetrics }) {
  // Only whether a request was today: a minute's ticks are plenty.
  const now = useNow(60_000);
  return (
    <Card title="Slowest requests" label={`${name}'s slowest requests`} heads={["Request", "Took", "Status", "When"]}>
      {metrics.slowest.map((request) => (
        <tr
          key={`${request.at}-${request.deployment}-${request.path}-${request.micros}`}
          className="border-t border-border"
        >
          <th scope="row" className={path}>
            {request.method} <Path text={request.path} />
          </th>
          <td className={cell}>{latency(request.micros)}</td>
          <td className={cx(cell, request.status >= 500 && "font-semibold text-danger")}>{request.status}</td>
          <td className={cell}>{stamp(request.at, now)}</td>
        </tr>
      ))}
    </Card>
  );
}

/** The servers that did not answer, named, so a gap in what is shown has a reason beside it. */
export function MissingServers({ missing, what }: { missing: readonly Missing[]; what: string }) {
  if (missing.length === 0) return null;
  const named = missing.map((m) => `${m.server} (${m.why})`).join(", ");
  return <Notice>{`Left out of ${what}: ${named}.`}</Notice>;
}

/** The busiest routes and slowest requests, side by side where there is room; nothing when nothing was counted. */
export function RoutesAndSlowest({ name, metrics }: { name: string; metrics?: FullMetrics }) {
  if (!metrics?.routes.length) return null;
  return (
    <div className="grid items-start gap-4 lg:grid-cols-2">
      <Routes name={name} metrics={metrics} />
      <Slowest name={name} metrics={metrics} />
    </div>
  );
}
