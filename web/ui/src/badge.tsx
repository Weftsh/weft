import type { ReactNode } from "react";

import { cx } from "./cx.ts";

export type Tone = "neutral" | "good" | "busy" | "bad" | "accent";

const TONES: Record<Tone, string> = {
  neutral: "border-border bg-muted text-muted-foreground",
  good: "border-good/30 bg-good/10 text-good",
  busy: "border-busy/30 bg-busy/10 text-busy",
  bad: "border-danger/30 bg-danger/10 text-danger",
  accent: "border-accent/30 bg-accent/10 text-accent",
};

/** A short state in words (never a colour alone): `ready`, `building`, `production`. */
export function Badge({ tone = "neutral", children }: { tone?: Tone; children: ReactNode }) {
  return (
    <span className={cx("inline-flex items-center rounded-full border px-2 py-0.5 text-xs font-medium", TONES[tone])}>
      {children}
    </span>
  );
}
