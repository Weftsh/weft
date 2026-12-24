// What the API answers about how a project's apps are doing: their minutes (decision 0054), what their servers keep of
// them (decision 0099) and production's uptime checks (decision 0055). Each mirrors a type in `crates/contracts`;
// every time is milliseconds since the Unix epoch.

/** `Fullness`: what one instance of an app held, beside what it was held to. */
export interface Fullness {
  /** The memory it used without its file cache, in megabytes. */
  readonly used_mb: number;
  readonly limit_mb: number;
}

/** `FullestView`: the instance nearest its own memory limit in the minutes read, and when. */
export interface Fullest extends Fullness {
  /** When the minute it was read in began: the newest of those as full. */
  readonly at: number;
}

/** `MinuteTotals`: what a project's apps answered in a minute, or in several added up. */
export interface MinuteTotals {
  readonly requests: number;
  /** Answered 1xx or 2xx. */
  readonly ok: number;
  readonly redirects: number;
  readonly client_errors: number;
  readonly server_errors: number;
  /** Half the answers' heads were ready within this many microseconds. */
  readonly p50_us: number;
  /** 95 in 100 were ready within this many. */
  readonly p95_us: number;
  readonly bytes_out: number;
  /** CPU time the apps used, in milliseconds; absent where the runtime cannot tell. */
  readonly cpu_ms?: number;
  /** The most memory they held at once, in megabytes; absent where the runtime cannot tell. */
  readonly memory_mb?: number;
  /** The fullest of their instances, the one nearest its own limit; absent where the runtime cannot tell. */
  readonly fullest?: Fullness;
}

/** `MinuteView`: one minute of a project, summed across its deployments and servers (decision 0054). */
export interface MinuteView extends MinuteTotals {
  /** When it began. */
  readonly at: number;
}

/** `MetricsView`: the minutes something was counted in, oldest first. */
export interface MetricsView {
  readonly minutes: readonly MinuteView[];
  /** The fullest instance of the deployment production serves now; absent where nothing measured one. */
  readonly fullest_production?: Fullest;
  /** The fullest instance of the other deployments that are routed now; absent where nothing measured one. */
  readonly fullest_previews?: Fullest;
}

/** `MetricsPoint`: one step of a period a server's router kept, its deployments added up (decision 0099). */
export interface MetricsPoint {
  /** Where it starts. */
  readonly at: number;
  readonly totals: MinuteTotals;
}

/** `RouteTotals`: one route's requests over a period: its path with what looks like an id made `:id`, or `(other)`. */
export interface RouteTotals {
  readonly route: string;
  readonly totals: MinuteTotals;
}

/** `SlowRequest`: one of the slowest requests of its minute. */
export interface SlowRequest {
  /** When its head was ready. */
  readonly at: number;
  readonly deployment: string;
  readonly method: string;
  /** Its path, never its query. */
  readonly path: string;
  readonly status: number;
  /** How long its head took, in microseconds. */
  readonly micros: number;
}

/** `FullMetrics`: a period of a project's minutes as a server's router keeps them, 14 days of them, or several
 * servers' added up (decision 0099). */
export interface FullMetrics {
  readonly from: number;
  readonly to: number;
  /** How long each point is, in milliseconds. */
  readonly step: number;
  /** The steps that saw requests, oldest first. */
  readonly points: readonly MetricsPoint[];
  /** The busiest routes, busiest first: 50 at most. */
  readonly routes: readonly RouteTotals[];
  /** The slowest requests, slowest first: 20 at most. */
  readonly slowest: readonly SlowRequest[];
}

/** `CheckView`: one check of production from outside (decision 0055). */
export interface UptimeCheck {
  /** When it was made, in milliseconds since the Unix epoch. */
  readonly at: number;
  /** Whether it found production up: an answer under 500. */
  readonly up: boolean;
  /** The answer's status; absent if no answer came. */
  readonly status?: number;
  /** Why no answer came; absent if one did. */
  readonly why?: string;
  readonly took_ms: number;
}

/** `OutageView`: a time production was down. */
export interface Outage {
  /** The first of the failed checks that made it down. */
  readonly started: number;
  /** The check that found it up again; absent while it lasts. */
  readonly ended?: number;
  /** What the check that made it down found: a status, or why no answer came. */
  readonly reason: string;
}

/** `UptimeView`: whether production is up and since when, as Weft's checks once a minute find it. */
export interface UptimeView {
  /** Where production is checked; absent while there is no production, or the project is private. */
  readonly url?: string;
  /** The project is private (decision 0167): nothing checks it from outside, where it has no address. */
  readonly private?: boolean;
  /** Absent before the first check. */
  readonly status?: "up" | "down";
  readonly since?: number;
  /** How many of the last 24 hours' checks found it up, of how many. */
  readonly answered: number;
  readonly checked: number;
  /** The last hour's checks, oldest first. */
  readonly checks: readonly UptimeCheck[];
  /** The last 30 days' outages, oldest first; the last may still be going on. */
  readonly outages: readonly Outage[];
}
