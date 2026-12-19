"use client";

// A project's metrics: what its apps did over the last hour, six hours or day, as the control plane keeps it with
// what they used of their server (decision 0054), or over the last 7 or 14 days, as each of its servers keeps what
// its router counted (decision 0099). The figures say how it is going at a glance; the charts say when; below them,
// the busiest routes and the slowest requests, from the servers for every period; the table holds every minute or
// hour. The control plane is read again every 20 seconds, the servers every minute. Which period is in the address.

import type { MinuteView, Project } from "@weft/sdk";
import { cx, Notice, Words } from "@weft/ui";
import { useEffect } from "react";

import { asMinutes } from "./full-metrics.ts";
import { metricsHref } from "./links.ts";
import { Charts } from "./metrics-chart.tsx";
import { metricsRead, type Period, periodOf, PERIODS } from "./metrics-periods.ts";
import { MissingServers, RoutesAndSlowest } from "./metrics-routes.tsx";
import { Table } from "./metrics-table.tsx";
import { bars, count, cpu, latency, share, size, totals } from "./metrics-words.ts";
import { useFullMetrics } from "./use-full-metrics.ts";
import { useNow } from "./use-now.ts";
import { useOperation } from "./use-operation.ts";

/** How often the tab reads again, in milliseconds. */
const EVERY_MS = 20_000;

function Periods({ name, current }: { name: string; current: Period }) {
  return (
    <nav aria-label="How far back" className="max-w-full">
      <ul className="flex flex-wrap rounded-md border border-border bg-card p-0.5 text-sm">
        {PERIODS.map((period) => (
          <li key={period.hours}>
            <a
              href={metricsHref(name, period.hours)}
              aria-current={period === current ? "page" : undefined}
              className={cx(
                "inline-flex h-8 items-center whitespace-nowrap rounded px-2 focus-visible:outline-2 focus-visible:outline-ring sm:px-3",
                period === current
                  ? "bg-muted font-medium text-foreground"
                  : "text-muted-foreground hover:text-foreground",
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

/** The period at a glance; what the apps held of their server only from the control plane, which alone keeps it. */
function Figures({ minutes, hours = false }: { minutes: readonly MinuteView[]; hours?: boolean }) {
  const all = totals(minutes);
  const failed = `${count(all.serverErrors)} answered 5xx, ${count(all.clientErrors)} 4xx`;
  return (
    <dl className={cx("grid grid-cols-2 gap-3", hours ? "lg:grid-cols-3" : "lg:grid-cols-4")}>
      <Figure label="Requests" value={count(all.requests)} note={`${size(all.bytesOut)} sent`} />
      <Figure label="Server errors" value={share(all.serverErrors, all.requests)} note={failed} />
      <Figure
        label={hours ? "Slowest hour, p95" : "Slowest minute, p95"}
        value={all.slowestP95 === undefined ? "–" : latency(all.slowestP95)}
        note="95 in 100 answered within it"
      />
      {hours ? null : (
        <Figure
          label="Memory"
          value={all.memoryNow === undefined ? "–" : `${all.memoryNow} MB`}
          note={all.cpuMs === undefined ? "not measured on this server" : `latest; ${cpu(all.cpuMs)} of CPU in all`}
        />
      )}
    </dl>
  );
}

function Loading() {
  return (
    <p aria-busy="true" className="text-sm text-muted-foreground">
      Loading metrics…
    </p>
  );
}

function Nothing({ text }: { text: string }) {
  return (
    <p className="rounded-lg border border-border bg-card p-4 text-sm">
      <Words text={text} />
    </p>
  );
}

/** A period the control plane keeps: its minutes, and below them what the servers kept of the same period. */
function Counted({ project, hours, period }: { project: Project; hours: string | null; period: Period }) {
  const read = useOperation("metrics.get", metricsRead(project.name, hours));
  const servers = useFullMetrics(project.name, period.hours * 60);
  const { reload } = read;
  useEffect(() => {
    const every = setInterval(reload, EVERY_MS);
    return () => clearInterval(every);
  }, [reload]);
  const minutes = read.data?.minutes;
  const now = useNow(EVERY_MS);
  return (
    <>
      {read.error ? <Notice tone="error">{read.error.message}</Notice> : null}
      {!minutes && !read.error ? <Loading /> : null}
      {minutes?.length === 0 ? (
        <Nothing
          text={`Nothing counted for ${project.name} in ${period.phrase}. Its router counts every request its apps answer, and its server sends the counts within seconds; \`weft metrics ${project.name}\` reads the same.`}
        />
      ) : null}
      {minutes?.length ? (
        <>
          <Figures minutes={minutes} />
          <Charts bars={bars(minutes, period, now)} period={period} />
          <MissingServers missing={servers.missing} what="the busiest routes and slowest requests" />
          <RoutesAndSlowest name={project.name} metrics={servers.metrics} />
          <Table name={project.name} minutes={minutes} />
        </>
      ) : null}
    </>
  );
}

/** A period only the servers keep: what each one's router counted, added up. */
function Kept({ project, period }: { project: Project; period: Period }) {
  const minutes = period.hours * 60;
  const read = useFullMetrics(project.name, minutes);
  const { metrics } = read;
  const points = metrics ? asMinutes(metrics) : undefined;
  const now = useNow(EVERY_MS);
  if (read.error) return <Notice tone="error">{read.error}</Notice>;
  if (read.servers === undefined) return <Loading />;
  if (read.servers === 0) {
    return <Nothing text={`No server runs ${project.name} yet, so none keeps what its router counted.`} />;
  }
  return (
    <>
      <MissingServers missing={read.missing} what="what is shown" />
      {points?.length === 0 ? (
        <Nothing
          text={`Nothing counted for ${project.name} in ${period.phrase}. Each of its servers keeps two weeks of what its router counted; \`weft metrics ${project.name} --full --minutes ${minutes}\` reads the same.`}
        />
      ) : null}
      {metrics && points?.length ? (
        <>
          <Figures minutes={points} hours />
          <Charts bars={bars(points, period, now)} period={period} />
          <RoutesAndSlowest name={project.name} metrics={metrics} />
          <Table name={project.name} minutes={points} hours={metrics.step >= 3_600_000} />
        </>
      ) : null}
    </>
  );
}

export function Metrics({ project, hours }: { project: Project; hours: string | null }) {
  const period = periodOf(hours);
  return (
    <section aria-labelledby="metrics-heading" className="grid gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="metrics-heading" className="text-base font-semibold">
          Metrics
        </h2>
        <Periods name={project.name} current={period} />
      </div>
      {period.fromServers ? (
        <Kept key={period.hours} project={project} period={period} />
      ) : (
        <Counted project={project} hours={hours} period={period} />
      )}
    </section>
  );
}
