// Pure figures for the metrics tab's three calm upgrades: how wide a slow request's bar is, how the busiest
// routes fold into a top-N share with "Other" (the router's `(other)` bucket included), and where a bucket's
// p50 → p95 latency band sits on the chart's scale. No invented phases, targets or SLA colours.

/** The route name a server's router uses for every path a minute did not keep (decision 0099). */
export const OTHER_ROUTE = "(other)";

/** How many named routes the compact breakdown shows before the rest fold into "Other". */
export const TOP_ROUTES = 6;

/** Tint for a slow request's bar from its HTTP status alone. */
export type StatusTone = "server" | "client" | "neutral";

export function statusTone(status: number): StatusTone {
  if (status >= 500) return "server";
  if (status >= 400) return "client";
  return "neutral";
}

/** How wide a proportional bar is, as a percent of its track (0–100). Nothing when there is no scale. */
export function proportionalShare(value: number, max: number): number {
  if (!(max > 0) || !(value > 0)) return 0;
  return Math.min(100, (value / max) * 100);
}

/** One route as the breakdown folds it: counts and the period's p95, already sorted busiest first. */
export interface RouteCount {
  readonly route: string;
  readonly requests: number;
  readonly clientErrors: number;
  readonly serverErrors: number;
  readonly p95: number;
}

/** A row in the compact list: a named route, or the folded "Other" bucket. */
export interface FoldedRoute {
  readonly route: string;
  readonly requests: number;
  /** Share of the period total, 0–1. */
  readonly ofTotal: number;
  readonly clientErrors: number;
  readonly serverErrors: number;
  readonly p95: number;
  readonly folded: boolean;
}

/** The period's routes as a top-N share plus "Other", and the full list for the expanded table. */
export interface FoldedRoutes {
  readonly total: number;
  readonly compact: readonly FoldedRoute[];
  readonly all: readonly FoldedRoute[];
}

function ofTotal(requests: number, total: number): number {
  return total > 0 ? requests / total : 0;
}

function asRow(route: RouteCount, total: number, folded: boolean): FoldedRoute {
  return {
    route: route.route,
    requests: route.requests,
    ofTotal: ofTotal(route.requests, total),
    clientErrors: route.clientErrors,
    serverErrors: route.serverErrors,
    p95: route.p95,
    folded,
  };
}

/** Fold `routes` (busiest first) into the top `top` named paths plus "Other", merging the router's `(other)`. */
export function foldRoutes(routes: readonly RouteCount[], top = TOP_ROUTES): FoldedRoutes {
  const total = routes.reduce((sum, route) => sum + route.requests, 0);
  const named = routes.filter((route) => route.route !== OTHER_ROUTE);
  const bucket = routes.find((route) => route.route === OTHER_ROUTE);
  const head = named.slice(0, Math.max(0, top));
  const tail = named.slice(Math.max(0, top));
  const leftover = bucket ? [...tail, bucket] : tail;
  const compact: FoldedRoute[] = head.map((route) => asRow(route, total, false));
  if (leftover.length > 0) {
    const requests = leftover.reduce((sum, route) => sum + route.requests, 0);
    compact.push({
      route: "Other",
      requests,
      ofTotal: ofTotal(requests, total),
      clientErrors: leftover.reduce((sum, route) => sum + route.clientErrors, 0),
      serverErrors: leftover.reduce((sum, route) => sum + route.serverErrors, 0),
      p95: leftover.reduce((slowest, route) => Math.max(slowest, route.p95), 0),
      folded: true,
    });
  }
  const all = routes.map((route) =>
    asRow(route.route === OTHER_ROUTE ? { ...route, route: "Other" } : route, total, route.route === OTHER_ROUTE),
  );
  return { total, compact, all };
}

/** Where a bucket's p50 → p95 band sits on a chart scaled to `scale` (usually the period's slowest p95). */
export interface LatencyRange {
  /** Bottom of the band as a fraction of the scale (0–1). */
  readonly from: number;
  /** Top of the band as a fraction of the scale (0–1). */
  readonly to: number;
}

/** A calm p50 → p95 range on `scale`. Nothing when there is no latency or no scale; a hairline when they match. */
export function latencyRange(
  p50: number | undefined,
  p95: number | undefined,
  scale: number,
): LatencyRange | undefined {
  if (!(scale > 0) || p50 === undefined || p95 === undefined) return undefined;
  const low = Math.min(p50, p95);
  const high = Math.max(p50, p95);
  return { from: low / scale, to: high / scale };
}

/** A route's share of the period as a person reads it: "75%", "0.4%", "none". */
export function routeShare(ofTotal: number): string {
  if (!(ofTotal > 0)) return "none";
  const percent = ofTotal * 100;
  if (percent < 0.1) return "under 0.1%";
  return percent < 10 ? `${percent.toFixed(1)}%` : `${Math.round(percent)}%`;
}
