"use client";

// Server Hygiene & Patch Status (decision 0212): informational posture on a server the team owns.
// You own your server's security — Weft does not promise 0-day protection, EDR, or managed security.

import type { Server } from "@weft/sdk";
import { Badge, type Tone } from "@weft/ui";

const TONES: Record<string, Tone> = {
  ok: "good",
  attention: "busy",
  unknown: "neutral",
};

export function ServerHygiene({ server }: { server: Server }) {
  const hygiene = server.hygiene;
  if (!hygiene) return null;
  const tone = TONES[hygiene.standing] ?? "neutral";
  return (
    <section role="region" aria-label="Server Hygiene & Patch Status" className="grid gap-1.5">
      <p className="flex flex-wrap items-center gap-2 text-sm">
        <span className="font-medium">Server Hygiene & Patch Status</span>
        <Badge tone={tone}>{hygiene.standing}</Badge>
      </p>
      <p className="text-xs text-muted-foreground">{hygiene.summary}</p>
      <p className="text-xs text-muted-foreground">
        You own your server&apos;s security. These checks are informational — not 0-day protection, EDR, or managed
        security.
      </p>
    </section>
  );
}
