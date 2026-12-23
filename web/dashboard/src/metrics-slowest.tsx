"use client";

// The period's slowest requests (decision 0099): each row keeps its method, path, duration, status and time, with a
// thin bar sized against the slowest in the list and tinted by status. On a narrow phone the bar sits full-width
// under the path and the numbers line up on the right.

import type { FullMetrics, SlowRequest } from "@weft/sdk";
import { cx, Meter } from "@weft/ui";

import { proportionalShare, statusTone } from "./metrics-bars.ts";
import { latency } from "./metrics-words.ts";
import { stamp } from "./stamp.ts";
import { useNow } from "./use-now.ts";

/** A path that breaks only after a slash, where a narrow screen needs it to. */
export function Path({ text }: { text: string }) {
  const parts = text.split("/");
  return parts.map((part, index) => (
    <span key={index}>
      {index > 0 ? "/" : null}
      {part}
      {index < parts.length - 1 ? <wbr /> : null}
    </span>
  ));
}

function toneClass(status: number): string {
  const tone = statusTone(status);
  if (tone === "server") return "text-danger font-semibold";
  if (tone === "client") return "text-busy";
  return "";
}

function Row({ request, slowest, now }: { request: SlowRequest; slowest: number; now: number }) {
  const share = proportionalShare(request.micros, slowest);
  const tone = statusTone(request.status);
  return (
    <li className="grid gap-1.5 border-t border-border px-3 py-2 text-sm">
      <div className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-3 gap-y-1 max-[419px]:flex-col max-[419px]:items-stretch">
        <p className="min-w-0 font-mono text-xs break-words">
          {request.method} <Path text={request.path} />
        </p>
        <p className="flex shrink-0 flex-wrap items-baseline gap-x-3 tabular-nums text-muted-foreground max-[419px]:justify-end">
          <span className="text-foreground">{latency(request.micros)}</span>
          <span className={cx(toneClass(request.status))}>{request.status}</span>
          <span>{stamp(request.at, now)}</span>
        </p>
      </div>
      <Meter
        value={share}
        tone={tone}
        label={`Took ${latency(request.micros)}, ${Math.round(share)}% of the slowest`}
        className="w-full"
      />
    </li>
  );
}

export function Slowest({ name, metrics }: { name: string; metrics: FullMetrics }) {
  const now = useNow(60_000);
  const slowest = Math.max(0, ...metrics.slowest.map((request) => request.micros));
  if (metrics.slowest.length === 0) return null;
  return (
    <section className="grid min-w-0 content-start rounded-lg border border-border bg-card">
      <h3 className="px-4 py-2 text-sm font-semibold">Slowest requests</h3>
      <div
        tabIndex={0}
        role="region"
        aria-label={`${name}'s slowest requests`}
        className="max-h-80 overflow-auto border-t border-border"
      >
        <ol className="m-0 list-none p-0">
          {metrics.slowest.map((request) => (
            <Row
              key={`${request.at}-${request.deployment}-${request.path}-${request.micros}`}
              request={request}
              slowest={slowest}
              now={now}
            />
          ))}
        </ol>
      </div>
    </section>
  );
}
