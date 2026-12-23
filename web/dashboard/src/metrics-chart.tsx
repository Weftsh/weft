"use client";

// The metrics tab's two charts, one above the other on the same time axis (decision 0054): requests in each bar,
// stacked by how they were answered, and each bar's answer latency as a calm p50 → p95 range in neutral ink, since
// latency has a scale of its own and never shares an axis with a count. Pointing at a bar, in either, says what it
// counted on the line above; until then that line is the newest bar with requests.

import { cx } from "@weft/ui";
import { type ReactNode, useState } from "react";

import { latencyRange } from "./metrics-bars.ts";
import type { Period } from "./metrics-periods.ts";
import { type Bar, count, type Edges, latency, per as perBar, readout } from "./metrics-words.ts";

const SERIES = [
  { key: "answered", label: "Answered", swatch: "bg-chart-answered" },
  { key: "clientErrors", label: "4xx", swatch: "bg-chart-client" },
  { key: "serverErrors", label: "5xx", swatch: "bg-chart-server" },
] as const;

/** A count's column: its segments share the column's height, each at least two pixels, with a gap of the card
 * between them; only the top, where the data ends, is rounded. */
function Stack({ bar, most }: { bar: Bar; most: number }) {
  const parts = SERIES.filter((series) => bar[series.key] > 0);
  if (parts.length === 0) return null;
  return (
    <div
      className="flex flex-col-reverse gap-[2px] overflow-hidden rounded-t-[4px]"
      style={{ height: `${(bar.requests / most) * 100}%`, minHeight: `${parts.length * 4 - 2}px` }}
    >
      {parts.map((series) => (
        <div key={series.key} className={cx("min-h-[2px]", series.swatch)} style={{ flex: `${bar[series.key]} 1 0` }} />
      ))}
    </div>
  );
}

/** One bar's p50 → p95 band on the latency scale: typical speed at the bottom of the mark, slow tail at the top. */
function Range({ bar, scale }: { bar: Bar; scale: number }) {
  const range = latencyRange(bar.p50, bar.p95, scale);
  if (!range) return null;
  const height = Math.max((range.to - range.from) * 100, 0);
  return (
    <div
      title={`p50 ${latency(bar.p50 ?? 0)} → p95 ${latency(bar.p95 ?? 0)}`}
      className="absolute inset-x-0 min-h-[2px] rounded-[2px] bg-muted-foreground"
      style={{ bottom: `${range.from * 100}%`, height: height === 0 ? undefined : `${height}%` }}
    />
  );
}

/** One plot: a column per bar, each the full height so a pointer finds it, the one pointed at shaded. */
function Plot({
  label,
  scale,
  height,
  bars,
  shown,
  onPoint,
  column,
}: {
  label: string;
  scale: string;
  height: string;
  bars: readonly Bar[];
  shown: number;
  onPoint: (index: number | undefined) => void;
  column: (bar: Bar) => ReactNode;
}) {
  return (
    <div className="grid gap-1">
      <span aria-hidden="true" className="text-xs tabular-nums text-muted-foreground">
        {scale}
      </span>
      <div
        role="img"
        aria-label={label}
        onPointerLeave={() => onPoint(undefined)}
        className={cx("relative flex items-stretch gap-px border-b border-border sm:gap-[2px]", height)}
      >
        <span className="pointer-events-none absolute inset-x-0 top-0 border-t border-dashed border-border" />
        {bars.map((bar, index) => (
          <div
            key={bar.at}
            onPointerEnter={() => onPoint(index)}
            className={cx("relative flex min-w-0 flex-1 flex-col justify-end", index === shown && "bg-muted")}
          >
            {column(bar)}
          </div>
        ))}
      </div>
    </div>
  );
}

function newestWithRequests(bars: readonly Bar[]): number {
  for (let index = bars.length - 1; index >= 0; index -= 1) if (bars[index]?.requests) return index;
  return bars.length - 1;
}

export function Charts({ bars, period, edges }: { bars: readonly Bar[]; period: Period; edges: Edges }) {
  const [pointed, setPointed] = useState<number>();
  const shown = pointed ?? newestWithRequests(bars);
  const bar = bars[shown];
  const most = Math.max(1, ...bars.map((b) => b.requests));
  const slowest = Math.max(1, ...bars.map((b) => b.p95 ?? 0));
  const per = perBar(period);
  return (
    <figure className="grid min-w-0 gap-3 rounded-lg border border-border bg-card p-4">
      <figcaption className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <span className="text-sm font-semibold">Requests per {per}</span>
        <ul aria-label="Colours" className="flex flex-wrap gap-x-3 text-xs text-muted-foreground">
          {SERIES.map((series) => (
            <li key={series.key} className="flex items-center gap-1.5">
              <span aria-hidden="true" className={cx("size-2.5 rounded-[2px]", series.swatch)} />
              {series.label}
            </li>
          ))}
        </ul>
      </figcaption>
      <p className="min-h-5 text-sm tabular-nums">{bar ? readout(bar, period) : null}</p>
      <Plot
        label={`Requests per ${per} ${edges.over}, at most ${count(most)} in one`}
        scale={count(most)}
        height="h-32"
        bars={bars}
        shown={shown}
        onPoint={setPointed}
        column={(b) => <Stack bar={b} most={most} />}
      />
      <span className="text-sm font-semibold">Answer latency (p50 → p95)</span>
      <Plot
        label={`Typical to slow answers in each bar ${edges.over}, at most ${latency(slowest)}`}
        scale={latency(slowest)}
        height="h-16"
        bars={bars}
        shown={shown}
        onPoint={setPointed}
        column={(b) => <Range bar={b} scale={slowest} />}
      />
      <div aria-hidden="true" className="flex justify-between text-xs tabular-nums text-muted-foreground">
        <span>{edges.from}</span>
        <span>{edges.to}</span>
      </div>
    </figure>
  );
}
