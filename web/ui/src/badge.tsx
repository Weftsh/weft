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

/**
 * A short state in words (never a colour alone): `ready`, `building`, `production`. A row that is short of room splits
 * none of them; one longer than its row, as a branch may be, breaks, in a box of its own that may be narrower than it.
 */
export function Badge({ tone = "neutral", children }: { tone?: Tone; children: ReactNode }) {
  return (
    <span
      className={cx(
        "inline-flex max-w-full items-center rounded-full border px-2 py-0.5 text-xs font-medium wrap-break-word",
        TONES[tone],
      )}
    >
      <span className="min-w-0">{children}</span>
    </span>
  );
}
