import type { ReactNode } from "react";

import { cx, dressed } from "./cx.ts";

/** Tint for a thin proportional meter: status classes for slow requests, or a calm share segment. */
export type MeterTone = "neutral" | "client" | "server" | "share";

const FILLS: Record<MeterTone, string> = {
  neutral: "bg-foreground/45",
  client: "bg-chart-client",
  server: "bg-chart-server",
  share: "bg-foreground/55",
};

/** A thin horizontal meter: `value` is 0–100 percent of the track. */
export function Meter({
  value,
  tone = "neutral",
  label,
  className,
}: {
  value: number;
  tone?: MeterTone;
  label?: string;
  className?: string;
}) {
  const now = Math.max(0, Math.min(100, value));
  return (
    <div
      role="meter"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(now)}
      className={dressed("own:h-1 own:overflow-hidden own:rounded-full own:bg-muted", className)}
    >
      <div className={cx("h-full rounded-full", FILLS[tone])} style={{ width: `${now}%` }} />
    </div>
  );
}

/** One segment of a stacked share meter: `share` is 0–1 of the whole. */
export interface StackSegment {
  readonly key: string;
  readonly share: number;
  readonly label?: string;
  readonly className?: string;
}

/** A calm stacked share bar across routes (or any parts that add up to the whole). */
export function StackMeter({
  segments,
  label,
  className,
}: {
  segments: readonly StackSegment[];
  label?: string;
  className?: string;
}) {
  const parts = segments.filter((segment) => segment.share > 0);
  return (
    <div
      role="img"
      aria-label={label}
      className={dressed("own:flex own:h-2 own:overflow-hidden own:rounded-full own:bg-muted", className)}
    >
      {parts.map((segment) => (
        <div
          key={segment.key}
          title={segment.label}
          className={dressed("own:h-full own:min-w-px", segment.className ?? FILLS.share)}
          style={{ flexGrow: segment.share, flexBasis: 0 }}
        />
      ))}
    </div>
  );
}

/** A labelled block that holds a meter and optional secondary copy. */
export function MeterBlock({ children, className }: { children: ReactNode; className?: string }) {
  return <div className={dressed("own:grid own:min-w-0 own:gap-1", className)}>{children}</div>;
}
