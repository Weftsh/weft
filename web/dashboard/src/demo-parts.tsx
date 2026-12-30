"use client";

// What only somebody in the demo sees, or on the way in to it: fetched together and by one name, as every page carries the
// name of each part that comes later.

import { DEMO_URL } from "@weft/sdk";

import { DemoBar } from "./demo-bar.tsx";
import { DemoPage } from "./demo-page.tsx";
import type { LeftOut } from "./demo.ts";

export function DemoPart({ part }: { part: "bar" | "way in" | LeftOut }) {
  if (part === "bar") return <DemoBar />;
  if (part !== "way in") return <DemoPage of={part} />;
  // On the sign-in page, quieter than its button and than "Sign in".
  return (
    <a
      href={DEMO_URL}
      className="py-0.5 text-muted-foreground underline decoration-muted-foreground/50 underline-offset-4 hover:text-foreground"
    >
      Look around the demo
    </a>
  );
}
