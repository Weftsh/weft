"use client";

// A page, or a tab of a project's, that the demo has no samples of: what it is for, and the way to one's own. It asks the
// API for nothing.

import { signInUrl } from "@weft/sdk";
import { buttonClass } from "@weft/ui";

import type { LeftOut } from "./demo.ts";
import { PURPOSE } from "./demo-words.ts";

export function DemoPage({ of }: { of: LeftOut }) {
  const { title, what } = PURPOSE[of];
  return (
    <div className="grid max-w-prose justify-items-start gap-4">
      <div className="grid gap-1">
        {of === title ? (
          <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
        ) : (
          <h2 className="text-base font-semibold">{title}</h2>
        )}
        <p className="text-sm text-muted-foreground">{what}</p>
      </div>
      <p className="text-sm">The demo leaves this out. Sign in to use it with your own apps.</p>
      <a href={signInUrl("/", "demo")} className={buttonClass("secondary")}>
        Continue with GitHub
      </a>
    </div>
  );
}
