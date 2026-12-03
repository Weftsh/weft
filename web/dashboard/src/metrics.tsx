"use client";

// A project's metrics (decision 0054): what its apps did over the last hour, six hours or day, as `weft metrics`
// reads it. Four figures say how it is going at a glance; the charts say when; the table holds every minute. Read
// again every 20 seconds, since a server sends its minutes within seconds. Which period is in the address.

import type { MinuteView, Project } from "@weft/sdk";
import { cx, Notice, Words } from "@weft/ui";
import { useEffect } from "react";

import { metricsHref } from "./links.ts";
import { Charts } from "./metrics-chart.tsx";
import { metricsRead, type Period, periodOf, PERIODS } from "./metrics-periods.ts";
import { bars, count, cpu, latency, share, size, totals } from "./metrics-words.ts";
import { useOperation } from "./use-operation.ts";
import { minuteOf } from "./when.ts";

/** How often the tab reads again, in milliseconds. */
const EVERY_MS = 20_000;

function Periods({ name, current }: { name: string; current: Period }) {
  return (
    <nav aria-label="How far back">
      <ul className="flex rounded-md border border-border bg-card p-0.5 text-sm">
        {PERIODS.map((period) => (
          <li key={period.hours}>
            <a
              href={metricsHref(name, period.hours)}
              aria-current={period === current ? "page" : undefined}
              className={cx(
                "inline-flex h-8 items-center rounded px-3 focus-visible:outline-2 focus-visible:outline-ring",
                period === current ? "bg-muted font-medium text-foreground" : "text-muted-foreground hover:text-foreground",
              )}
            >
              {period.label}
            </a>
          </li>
        ))}
      </ul>
    </nav>
  );
}

function Figure({ label, value, note }: { label: string; value: string; note: string }) {
  return (
    <div className="grid content-start gap-0.5 rounded-lg border border-border bg-card p-3">
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className="text-2xl font-semibold tabular-nums">{value}</dd>
      <dd className="text-xs text-muted-foreground">{note}</dd>
    </div>
  );
}

function Figures({ minutes }: { minutes: readonly MinuteView[] }) {
  const all = totals(minutes);
  const failed = `${count(all.serverErrors)} answered 5xx, ${count(all.clientErrors)} 4xx`;
  return (
    <dl className="grid grid-cols-2 gap-3 lg:grid-cols-4">
      <Figure label="Requests" value={count(all.requests)} note={`${size(all.bytesOut)} sent`} />
      <Figure label="Server errors" value={share(all.serverErrors, all.requests)} note={failed} />
      <Figure
        label="Slowest minute, p95"
        value={all.slowestP95 === undefined ? "–" : latency(all.slowestP95)}
        note="95 in 100 answered within it"
      />
      <Figure
        label="Memory"
        value={all.memoryNow === undefined ? "–" : `${all.memoryNow} MB`}
        note={all.cpuMs === undefined ? "not measured on this server" : `latest; ${cpu(all.cpuMs)} of CPU in all`}
      />
    </dl>
  );
}

const optional = (value: number | undefined, say: (n: number) => string) => (value === undefined ? "–" : say(value));

function Table({ name, minutes }: { name: string; minutes: readonly MinuteView[] }) {
  const heads = ["Time", "Requests", "4xx", "5xx", "p95", "Sent", "CPU", "Memory"];
  return (
    <details className="min-w-0 rounded-lg border border-border bg-card">
      <summary className="cursor-pointer px-4 py-2 text-sm font-medium">Every minute</summary>
      <div tabIndex={0} role="region" aria-label={`${name}'s minutes`} className="max-h-80 overflow-auto border-t border-border">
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
          <tbody>
            {[...minutes].reverse().map((m) => (
              <tr key={m.at} className="border-t border-border">
                <th scope="row" className="px-3 py-1 text-left font-normal">
                  {minuteOf(m.at)}
                </th>
                <td className="px-3 py-1">{count(m.requests)}</td>
                <td className="px-3 py-1">{count(m.client_errors)}</td>
                <td className="px-3 py-1">{count(m.server_errors)}</td>
                <td className="px-3 py-1">{m.requests ? latency(m.p95_us) : "–"}</td>
                <td className="px-3 py-1">{size(m.bytes_out)}</td>
                <td className="px-3 py-1">{optional(m.cpu_ms, cpu)}</td>
                <td className="px-3 py-1">{optional(m.memory_mb, (mb) => `${mb} MB`)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </details>
  );
}

export function Metrics({ project, hours }: { project: Project; hours: string | null }) {
  const period = periodOf(hours);
  const read = useOperation("metrics.get", metricsRead(project.name, hours));
  const { reload } = read;
  useEffect(() => {
    const every = setInterval(reload, EVERY_MS);
    return () => clearInterval(every);
  }, [reload]);
  const minutes = read.data?.minutes;
  return (
    <section aria-labelledby="metrics-heading" className="grid gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="metrics-heading" className="text-base font-semibold">
          Metrics
        </h2>
        <Periods name={project.name} current={period} />
      </div>
      {read.error ? <Notice tone="error">{read.error.message}</Notice> : null}
      {!minutes && !read.error ? (
        <p aria-busy="true" className="text-sm text-muted-foreground">
          Loading metrics…
        </p>
      ) : null}
      {minutes?.length === 0 ? (
        <p className="rounded-lg border border-border bg-card p-4 text-sm">
          <Words
            text={`Nothing counted for ${project.name} in ${period.phrase}. Its router counts every request its apps answer, and its server sends the counts within seconds; \`weft metrics ${project.name}\` reads the same.`}
          />
        </p>
      ) : null}
      {minutes?.length ? (
        <>
          <Figures minutes={minutes} />
          <Charts bars={bars(minutes, period, Date.now())} period={period} />
          <Table name={project.name} minutes={minutes} />
        </>
      ) : null}
    </section>
  );
}
