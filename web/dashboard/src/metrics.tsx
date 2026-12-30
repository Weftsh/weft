"use client";

// A project's metrics: what its apps did over the last hour, six hours or day, as the control plane keeps it with
// what they used of their server (decision 0054), or over the last 7 or 14 days, as each of its servers keeps what
// its router counted (decision 0099). The figures say how it is going at a glance; the charts say when; below them,
// the busiest routes and the slowest requests, from the servers for every period; the table holds every minute or
// hour. The control plane is read again 20 seconds after it answers, the servers a minute after they do; when either is
// late or fails, the last figures stay, and say that they are old. Which period is in the address.

import type { MetricsView, MinuteView, Project } from "@weft/sdk";
import { cx, Words } from "@weft/ui";

import { inDemo } from "./demo.ts";
import { asMinutes } from "./full-metrics.ts";
import { projectHref } from "./links.ts";
import { Charts } from "./metrics-chart.tsx";
import { metricsRead, type Period, PERIODS } from "./metrics-periods.ts";
import { MissingServers, RoutesAndSlowest } from "./metrics-routes.tsx";
import { Table } from "./metrics-table.tsx";
import { Coming, isOld, Old, OrAgain, useUnanswered, type Unanswered } from "./old-answer.tsx";
import { bars, count, cpu, edges, latency, memoryNote, share, size, totals, type Totals } from "./metrics-words.ts";
import { useFullMetrics } from "./use-full-metrics.ts";
import { useNow } from "./use-now.ts";
import { useOperation } from "./use-operation.ts";

/** How long after each answer the tab reads again, in milliseconds. */
const EVERY_MS = 20_000;

/** A project's metrics, looking back over `hours`: the last one is what the tab opens on. */
function metricsHref(name: string, hours: number): string {
  const href = projectHref(name, "metrics");
  return hours === 1 ? href : `${href}&hours=${hours}`;
}

/** The demo has no servers to ask, so it offers what the control plane keeps alone. */
const offered = (period: Period) => !(period.fromServers && inDemo());

function Periods({ name, current }: { name: string; current: Period }) {
  return (
    <nav aria-label="How far back" className="max-w-full">
      <ul className="flex flex-wrap rounded-md border border-border bg-card p-0.5 text-sm">
        {PERIODS.filter(offered).map((period) => (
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

function Figure({ label, value, note, warns }: { label: string; value: string; note: string; warns?: boolean }) {
  return (
    <div className="grid content-start gap-0.5 rounded-lg border border-border bg-card p-3 max-lg:last:odd:col-span-2">
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className="text-2xl font-semibold tabular-nums">{value}</dd>
      <dd className={cx("text-xs text-balance", warns ? "text-busy" : "text-muted-foreground")}>{note}</dd>
    </div>
  );
}

/** What the apps used of their server, which the control plane alone keeps. */
function Used({ view, all, period }: { view: MetricsView; all: Totals; period: Period }) {
  const memory = memoryNote(view, all.memoryNow);
  return (
    <>
      <Figure
        label="Memory"
        value={all.memoryNow === undefined ? "–" : `${all.memoryNow} MB`}
        note={memory.text}
        warns={memory.nearlyFull}
      />
      <Figure
        label="CPU"
        value={all.cpuMs === undefined ? "–" : cpu(all.cpuMs)}
        note={all.cpuMs === undefined ? "not measured on this server" : `used in ${period.phrase}`}
      />
    </>
  );
}

/** The period at a glance; with the control plane's answer, `view`, also what the apps used of their server. */
function Figures({ minutes, period, view }: { minutes: readonly MinuteView[]; period: Period; view?: MetricsView }) {
  const all = totals(minutes);
  const failed = `${count(all.serverErrors)} answered 5xx, ${count(all.clientErrors)} 4xx`;
  return (
    <dl className={cx("grid grid-cols-2 gap-3", view ? "lg:grid-cols-5" : "lg:grid-cols-3")}>
      <Figure label="Requests" value={count(all.requests)} note={`${size(all.bytesOut)} sent`} />
      <Figure label="Server errors" value={share(all.serverErrors, all.requests)} note={failed} />
      <Figure
        label={view ? "Slowest minute, p95" : "Slowest hour, p95"}
        value={all.slowestP95 === undefined ? "–" : latency(all.slowestP95)}
        note="95 in 100 answered within it"
      />
      {view ? <Used view={view} all={all} period={period} /> : null}
    </dl>
  );
}

function Nothing({ text }: { text: string }) {
  return (
    <p className="rounded-lg border border-border bg-card p-4 text-sm">
      <Words text={text} />
    </p>
  );
}

/** The charts up to now, or up to the last answer once it is old, since what came after it is not known. */
function Drawn({ minutes, period, read }: { minutes: readonly MinuteView[]; period: Period; read: Unanswered }) {
  const now = useNow(EVERY_MS);
  const oldSince = isOld(read) ? read.at : undefined;
  const drawn = bars(minutes, period, oldSince ?? now);
  return <Charts bars={drawn} period={period} edges={edges(drawn, period, now, oldSince)} />;
}

/** A period the control plane keeps: its minutes, and below them what the servers kept of the same period. */
function Counted({ project, period }: { project: Project; period: Period }) {
  const read = useOperation("metrics.get", metricsRead(project.name, period), EVERY_MS);
  const servers = useFullMetrics(project.name, period.hours * 60);
  const view = read.last?.data;
  const minutes = view?.minutes;
  const going = useUnanswered(read);
  return (
    <>
      {minutes || read.error ? (
        <Old of={going} what="These figures are" reads="the metrics" />
      ) : (
        <Coming what="metrics" slow={going.slow} />
      )}
      {minutes?.length === 0 ? (
        <Nothing
          text={`Nothing counted for ${project.name} in ${period.phrase}. Its router counts every request its apps answer, and its server sends the counts within seconds; \`weft metrics ${project.name}\` reads the same.`}
        />
      ) : null}
      {minutes?.length ? (
        <>
          <Figures minutes={minutes} period={period} view={view} />
          <Drawn minutes={minutes} period={period} read={going} />
          <Old of={servers} what="The busiest routes and slowest requests are" above={[going]} />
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
  const old = <Old of={read} what="These figures are" reads="the metrics" />;
  if (read.servers === undefined) return read.error ? old : <Coming what="metrics" slow={read.slow} />;
  if (read.servers === 0) {
    return (
      <>
        {old}
        <Nothing text={`No server runs ${project.name} yet, so none keeps what its router counted.`} />
      </>
    );
  }
  return (
    <>
      {old}
      {/* Where no server answered at all this is what was read, unless `old` says more of it. */}
      <OrAgain of={read.error === undefined ? read : {}} what="the metrics">
        <MissingServers missing={read.missing} what="what is shown" />
      </OrAgain>
      {points?.length === 0 ? (
        <Nothing
          text={`Nothing counted for ${project.name} in ${period.phrase}. Each of its servers keeps two weeks of what its router counted; \`weft metrics ${project.name} --full --minutes ${minutes}\` reads the same.`}
        />
      ) : null}
      {metrics && points?.length ? (
        <>
          <Figures minutes={points} period={period} />
          <Drawn minutes={points} period={period} read={read} />
          <RoutesAndSlowest name={project.name} metrics={metrics} />
          <Table name={project.name} minutes={points} hours={metrics.step >= 3_600_000} />
        </>
      ) : null}
    </>
  );
}

export function Metrics({ project, period: asked }: { project: Project; period: Period }) {
  const period = offered(asked) ? asked : PERIODS[0];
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
        <Counted key={period.hours} project={project} period={period} />
      )}
    </section>
  );
}
