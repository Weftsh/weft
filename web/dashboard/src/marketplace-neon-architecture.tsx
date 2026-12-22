"use client";

// Self-Hosted Neon visual architecture: durable S3 WAL / object storage apart from ephemeral
// droplet compute. Phase 1 preview only — nothing is provisioned until Phase 2's agent runtime.

import { Badge } from "@weft/ui";

const STORAGE = [
  { label: "Backup bucket", detail: "Your S3-compatible object store" },
  { label: "WAL archive", detail: "Continuous write-ahead log segments" },
  { label: "Ownership", detail: "Zero lock-in — you keep the keys" },
] as const;

const COMPUTE = [
  { label: "Droplet / VPS", detail: "Ephemeral Postgres 16 process" },
  { label: "Sizing", detail: "Fits the server you connect" },
  { label: "Env wiring", detail: "DATABASE_URL into linked projects" },
] as const;

function Plane({
  title,
  eyebrow,
  tone,
  items,
}: {
  title: string;
  eyebrow: string;
  tone: "storage" | "compute";
  items: readonly { label: string; detail: string }[];
}) {
  const surface =
    tone === "storage"
      ? "border-good/35 bg-gradient-to-br from-good/10 via-card to-card"
      : "border-busy/35 bg-gradient-to-br from-busy/10 via-card to-card";
  const mark = tone === "storage" ? "bg-good/80" : "bg-busy/80";
  return (
    <div className={`min-w-0 rounded-lg border p-4 sm:p-5 ${surface}`}>
      <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">{eyebrow}</p>
      <h3 className="mt-1 text-base font-semibold tracking-tight text-foreground">{title}</h3>
      <ul className="mt-4 grid gap-3">
        {items.map((item) => (
          <li key={item.label} className="grid grid-cols-[auto_minmax(0,1fr)] gap-3">
            <span aria-hidden="true" className={`mt-1.5 size-2 shrink-0 rounded-full ${mark}`} />
            <span className="min-w-0">
              <span className="block text-sm font-medium text-foreground">{item.label}</span>
              <span className="block text-xs text-muted-foreground">{item.detail}</span>
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

/** Durable storage vs ephemeral compute — the split Self-Hosted Neon is built around. */
export function NeonArchitecture() {
  return (
    <section aria-labelledby="neon-architecture" className="grid gap-4">
      <div className="flex flex-wrap items-baseline gap-x-3 gap-y-2">
        <h2 id="neon-architecture" className="text-lg font-semibold tracking-tight">
          Storage and compute, split on purpose
        </h2>
        <Badge tone="busy">Phase 1 · preview</Badge>
      </div>
      <p className="max-w-prose text-sm text-muted-foreground">
        Durable WAL and backups live in your own bucket. Compute is a Postgres process on a server you bring —
        replaceable without losing history. Nothing below is live until Phase 2 starts the agent runtime.
      </p>
      <div className="grid gap-3 lg:grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] lg:items-stretch">
        <Plane title="Durable object storage" eyebrow="S3 WAL · your bucket" tone="storage" items={STORAGE} />
        <div
          aria-hidden="true"
          className="flex items-center justify-center gap-2 py-1 text-xs font-medium tracking-wide text-muted-foreground uppercase lg:flex-col lg:px-1"
        >
          <span className="hidden size-2 rounded-full bg-accent/70 motion-safe:animate-pulse lg:block" />
          <span className="rounded-md border border-border bg-muted/60 px-2 py-1">WAL archive</span>
          <span className="hidden h-8 w-px bg-border lg:block" />
          <span className="lg:hidden">→</span>
          <span className="hidden size-2 rounded-full bg-accent/70 motion-safe:animate-pulse motion-safe:[animation-delay:400ms] lg:block" />
        </div>
        <Plane title="Ephemeral compute" eyebrow="Droplet · your server" tone="compute" items={COMPUTE} />
      </div>
    </section>
  );
}
