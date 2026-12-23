// What a project's servers keep of its metrics (decision 0099): each server's router answers its own part to a link
// the control plane signs for five minutes, and the page adds the answers up as `weft metrics --full` does
// (`FullMetrics::plus` in `crates/contracts`): counts add, latencies take the higher, each list held to what one
// answer names.

import {
  ApiError,
  type FullMetrics,
  type MinuteTotals,
  type MinuteView,
  type RouteTotals,
  type SlowRequest,
} from "@weft/sdk";

/** How many routes and requests one answer names, as the router holds them. */
const BUSIEST_ROUTES = 50;
const SLOWEST_REQUESTS = 20;

/** Two minutes' worth as one: counts, bytes, CPU and memory add up; latencies are the higher of the two. */
export function plus(a: MinuteTotals, b: MinuteTotals): MinuteTotals {
  const sum = (x?: number, y?: number) => (x === undefined ? y : y === undefined ? x : x + y);
  const cpu = sum(a.cpu_ms, b.cpu_ms);
  const memory = sum(a.memory_mb, b.memory_mb);
  return {
    requests: a.requests + b.requests,
    ok: a.ok + b.ok,
    redirects: a.redirects + b.redirects,
    client_errors: a.client_errors + b.client_errors,
    server_errors: a.server_errors + b.server_errors,
    p50_us: Math.max(a.p50_us, b.p50_us),
    p95_us: Math.max(a.p95_us, b.p95_us),
    bytes_out: a.bytes_out + b.bytes_out,
    ...(cpu === undefined ? {} : { cpu_ms: cpu }),
    ...(memory === undefined ? {} : { memory_mb: memory }),
  };
}

function added<K>(entries: Iterable<readonly [K, MinuteTotals]>): Map<K, MinuteTotals> {
  const out = new Map<K, MinuteTotals>();
  for (const [key, totals] of entries) {
    const before = out.get(key);
    out.set(key, before ? plus(before, totals) : totals);
  }
  return out;
}

/** Several servers' answers for the same period as one; none when there are none. */
export function together(answers: readonly FullMetrics[]): FullMetrics | undefined {
  const [first] = answers;
  if (!first) return undefined;
  const points = [...added(answers.flatMap((a) => a.points.map((p) => [p.at, p.totals] as const)))]
    .sort(([a], [b]) => a - b)
    .map(([at, totals]) => ({ at, totals }));
  const routes: RouteTotals[] = [...added(answers.flatMap((a) => a.routes.map((r) => [r.route, r.totals] as const)))]
    .map(([route, totals]) => ({ route, totals }))
    .sort((a, b) => b.totals.requests - a.totals.requests || (a.route < b.route ? -1 : a.route > b.route ? 1 : 0))
    .slice(0, BUSIEST_ROUTES);
  const slowest: SlowRequest[] = answers
    .flatMap((a) => a.slowest)
    .sort((a, b) => b.micros - a.micros || a.at - b.at)
    .slice(0, SLOWEST_REQUESTS);
  return {
    from: Math.min(...answers.map((a) => a.from)),
    to: Math.max(...answers.map((a) => a.to)),
    step: Math.max(...answers.map((a) => a.step)),
    points,
    routes,
    slowest,
  };
}

/** The points as minutes, each starting where its step does, for the figures and charts the minutes draw. */
export function asMinutes(metrics: FullMetrics): MinuteView[] {
  return metrics.points.map((point) => ({ at: point.at, ...point.totals }));
}

/** A server's link, asking for the last `minutes`. */
export function forMinutes(url: string, minutes: number): string {
  return `${url}&minutes=${minutes}`;
}

/** Which servers' routers have not answered yet, in a sentence: the control plane has, so it is not what is slow. */
export function routersSlow(servers: readonly string[]): string {
  const [one = "", ...more] = servers;
  if (more.length === 0) return `The router of ${one} is slow to answer.`;
  return `The routers of ${more.slice(0, -1).reduce((all, name) => `${all}, ${name}`, one)} and ${more.at(-1)} are slow to answer.`;
}

/** Why a server's part is missing, as a person reads it: what its router answered, or that it did not. */
export function whyMissing(thrown: unknown): string {
  return thrown instanceof ApiError ? `its router answered ${thrown.status}` : "its router did not answer";
}
