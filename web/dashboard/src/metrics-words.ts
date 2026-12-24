// What a project's minutes say, as the metrics tab shows them (decision 0054): the period's minutes gathered into
// bars, the period summed, and each number in words a person reads at a glance.

import type { MetricsView, MinuteView } from "@weft/sdk";

import type { Period } from "./metrics-periods.ts";
import { dayOf, stamp } from "./stamp.ts";
import { minuteOf } from "./when.ts";

export const MINUTE_MS = 60_000;

/** One bar: the minutes from `at` for `perBar` minutes, summed. */
export interface Bar {
  readonly at: number;
  readonly requests: number;
  /** Answered 1xx, 2xx or 3xx. */
  readonly answered: number;
  readonly clientErrors: number;
  readonly serverErrors: number;
  /** The slowest of its minutes' p50, in microseconds; none without requests. */
  readonly p50?: number;
  /** The slowest of its minutes' p95, in microseconds; none without requests. */
  readonly p95?: number;
}

/** The period up to `now` in bars, oldest first, a bar with nothing in it where nothing was counted. */
export function bars(minutes: readonly MinuteView[], period: Period, now: number): Bar[] {
  const width = period.perBar * MINUTE_MS;
  // The page reads the time every so often, not as each answer comes: a newer minute than that ends the chart.
  const end = minutes.reduce((latest, minute) => Math.max(latest, minute.at), now);
  const last = end - (end % width);
  const count = (period.hours * 60) / period.perBar;
  const first = last - (count - 1) * width;
  const out = Array.from({ length: count }, (_, i) => ({
    at: first + i * width,
    requests: 0,
    answered: 0,
    clientErrors: 0,
    serverErrors: 0,
    p50: undefined as number | undefined,
    p95: undefined as number | undefined,
  }));
  for (const minute of minutes) {
    const bar = out[Math.floor((minute.at - first) / width)];
    if (!bar) continue;
    bar.requests += minute.requests;
    bar.answered += minute.ok + minute.redirects;
    bar.clientErrors += minute.client_errors;
    bar.serverErrors += minute.server_errors;
    if (minute.requests > 0) {
      bar.p50 = Math.max(bar.p50 ?? 0, minute.p50_us);
      bar.p95 = Math.max(bar.p95 ?? 0, minute.p95_us);
    }
  }
  return out;
}

/** The whole period, for the figures above the charts. */
export interface Totals {
  readonly requests: number;
  readonly clientErrors: number;
  readonly serverErrors: number;
  /** The slowest minute's p95, in microseconds; none without requests. */
  readonly slowestP95?: number;
  readonly bytesOut: number;
  readonly cpuMs?: number;
  /** The newest minute's memory, in megabytes. */
  readonly memoryNow?: number;
}

export function totals(minutes: readonly MinuteView[]): Totals {
  let sums = { requests: 0, clientErrors: 0, serverErrors: 0, bytesOut: 0 };
  let slowestP95: number | undefined;
  let cpuMs: number | undefined;
  for (const m of minutes) {
    sums = {
      requests: sums.requests + m.requests,
      clientErrors: sums.clientErrors + m.client_errors,
      serverErrors: sums.serverErrors + m.server_errors,
      bytesOut: sums.bytesOut + m.bytes_out,
    };
    if (m.requests > 0) slowestP95 = Math.max(slowestP95 ?? 0, m.p95_us);
    if (m.cpu_ms !== undefined) cpuMs = (cpuMs ?? 0) + m.cpu_ms;
  }
  const memoryNow = [...minutes].reverse().find((m) => m.memory_mb !== undefined)?.memory_mb;
  return { ...sums, slowestP95, cpuMs, memoryNow };
}

/** From this share of its limit on, an instance is nearly full. */
const NEARLY_FULL = 0.9;

/** What stands under the memory figure: the fullest instance beside its limit, production's before the previews'. */
export function memoryNote(view: MetricsView, memoryNow: number | undefined): { text: string; nearlyFull: boolean } {
  const held = view.fullest_production ?? view.fullest_previews;
  if (!held) return { text: memoryNow === undefined ? "not measured on this server" : "latest", nearlyFull: false };
  const nearlyFull = held.used_mb >= held.limit_mb * NEARLY_FULL;
  const what = view.fullest_production ? "fullest instance" : "fullest preview";
  const text = `${what} ${held.used_mb} of ${held.limit_mb} MB${nearlyFull ? ", nearly full" : ""}`;
  return { text, nearlyFull };
}

/** A count: in full under ten thousand, then 12.9K, 4.2M. */
export function count(n: number): string {
  if (n < 10_000) return n.toLocaleString("en");
  return new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 }).format(n);
}

/** A latency given in microseconds: "640 µs", "1.5 ms", "120 ms", "2.1 s". */
export function latency(micros: number): string {
  if (micros < 1_000) return `${Math.round(micros)} µs`;
  if (micros < 10_000) return `${(micros / 1_000).toFixed(1)} ms`;
  if (micros < 1_000_000) return `${Math.round(micros / 1_000)} ms`;
  return `${(micros / 1_000_000).toFixed(1)} s`;
}

/** A size in bytes: "34 B", "12 KB", "3.4 MB", "1.2 GB". */
export function size(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return unit === 0 || value >= 10 ? `${Math.round(value)} ${units[unit]}` : `${value.toFixed(1)} ${units[unit]}`;
}

/** CPU time in milliseconds: "9 ms", "1.2 s", "3.5 min". */
export function cpu(ms: number): string {
  if (ms < 1_000) return `${Math.round(ms)} ms`;
  if (ms < 60_000) return `${(ms / 1_000).toFixed(1)} s`;
  return `${(ms / 60_000).toFixed(1)} min`;
}

/** The share of requests that failed on the app's side, as a person reads it: "none", "0.4%", "12%". */
export function share(part: number, whole: number): string {
  if (part === 0 || whole === 0) return "none";
  const percent = (part / whole) * 100;
  if (percent < 0.1) return "under 0.1%";
  return percent < 10 ? `${percent.toFixed(1)}%` : `${Math.round(percent)}%`;
}

/** How long one bar is: "minute", "5 minutes", "4 hours". */
export function per(period: Period): string {
  if (period.perBar === 1) return "minute";
  return period.perBar < 60 ? `${period.perBar} minutes` : `${period.perBar / 60} hours`;
}

/** A bar's time of day, "14:05", or "14:05–14:10" for a bar of several minutes; with its day, "Mon 3 Dec 12:00–16:00",
 * for a bar of hours, since a period of them spans days. */
export function span(bar: Bar, period: Period, timeZone?: string): string {
  const start = minuteOf(bar.at, timeZone);
  if (period.perBar === 1) return start;
  const range = `${start}–${minuteOf(bar.at + period.perBar * MINUTE_MS, timeZone)}`;
  return period.perBar < 60 ? range : `${dayOf(bar.at, timeZone)} ${range}`;
}

/** What the two ends of the charts are called, and the time between them. */
export interface Edges {
  readonly from: string;
  readonly to: string;
  /** "over the last hour", or "from 13:08 to 14:07". */
  readonly over: string;
}

/** The ends of `drawn`: counted back from now, or, for figures that are old, last read at `oldSince`, the times they are. */
export function edges(drawn: readonly Bar[], period: Period, now: number, oldSince?: number, timeZone?: string): Edges {
  if (oldSince === undefined) return { from: `${period.label} ago`, to: "now", over: `over ${period.phrase}` };
  const from = stamp(drawn[0]?.at ?? oldSince, now, timeZone);
  const to = stamp(oldSince, now, timeZone);
  return { from, to, over: `from ${from} to ${to}` };
}

/** What a bar counted, in one line: "14:05 · 120 requests, 2 4xx, 1 5xx · p50 8 ms → p95 12 ms". */
export function readout(bar: Bar, period: Period, timeZone?: string): string {
  const when = span(bar, period, timeZone);
  if (bar.requests === 0) return `${when} · no requests`;
  const failed = [
    bar.clientErrors ? `${count(bar.clientErrors)} 4xx` : "",
    bar.serverErrors ? `${count(bar.serverErrors)} 5xx` : "",
  ].filter(Boolean);
  const requests = bar.requests === 1 ? "1 request" : `${count(bar.requests)} requests`;
  const latencyBand =
    bar.p50 === undefined || bar.p95 === undefined ? "" : ` · p50 ${latency(bar.p50)} → p95 ${latency(bar.p95)}`;
  return `${when} · ${[requests, ...failed].join(", ")}${latencyBand}`;
}
