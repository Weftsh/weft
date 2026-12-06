// What the API answers about how a project's apps are doing: their minutes (decision 0054) and production's uptime
// checks (decision 0055). Each mirrors a type in `crates/contracts`; every time is milliseconds since the Unix epoch.

/** `MinuteView`: one minute of a project, summed across its deployments and servers (decision 0054). */
export interface MinuteView {
  /** When it began. */
  readonly at: number;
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
}

/** `MetricsView`: the minutes something was counted in, oldest first. */
export interface MetricsView {
  readonly minutes: readonly MinuteView[];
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
  /** Where production is checked; absent while there is no production. */
  readonly url?: string;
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
