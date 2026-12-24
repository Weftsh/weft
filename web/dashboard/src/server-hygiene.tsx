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

/** What the checks are worth, said once under the list: it is true of every server in it. */
export function HygieneNote({ servers }: { servers: readonly Server[] }) {
  if (!servers.some((server) => server.hygiene)) return null;
  return (
    <p className="text-xs text-muted-foreground">
      You own your servers&apos; security. The hygiene checks are informational — not 0-day protection, EDR, or managed
      security.
    </p>
  );
}

export function ServerHygiene({ server }: { server: Server }) {
  const hygiene = server.hygiene;
  if (!hygiene) return null;
  const tone = TONES[hygiene.standing] ?? "neutral";
  return (
    <section role="region" aria-label={`Server Hygiene & Patch Status of ${server.id}`} className="grid gap-1.5">
      <p className="flex flex-wrap items-center gap-2 text-sm">
        <span className="font-medium">Server Hygiene & Patch Status</span>
        <Badge tone={tone}>{hygiene.standing}</Badge>
      </p>
      <p className="text-xs text-muted-foreground">{hygiene.summary}</p>
    </section>
  );
}
