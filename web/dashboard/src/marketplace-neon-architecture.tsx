"use client";

// Self-Hosted Neon visual architecture: ephemeral droplet compute archives WAL to durable S3
// object storage. Preview only — nothing is provisioned until the runtime lands.

import { Badge } from "@weft/ui";
import type { ReactNode } from "react";

const COMPUTE: readonly { label: string; detail: ReactNode }[] = [
  { label: "Droplet / VPS", detail: "Ephemeral Postgres 16 process" },
  { label: "Sizing", detail: "Fits the server you connect" },
  {
    label: "Env wiring",
    detail: (
      <>
        <span className="font-mono">DATABASE_URL</span> into linked projects
      </>
    ),
  },
];

const STORAGE: readonly { label: string; detail: ReactNode }[] = [
  { label: "Backup bucket", detail: "Your S3-compatible object store" },
  { label: "WAL archive", detail: "Continuous write-ahead log segments" },
  { label: "Ownership", detail: "Zero lock-in — you keep the keys" },
];

function Plane({
  title,
  eyebrow,
  mark,
  items,
}: {
  title: string;
  eyebrow: string;
  mark: string;
  items: readonly { label: string; detail: ReactNode }[];
}) {
  return (
    <div className="min-w-0 rounded-lg border border-border bg-card p-4 sm:p-5">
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

/** Durable storage vs ephemeral compute — WAL flows from compute into your bucket. */
export function NeonArchitecture() {
  return (
    <section aria-labelledby="neon-architecture" className="grid gap-4">
      <div className="flex flex-wrap items-baseline gap-x-3 gap-y-2">
        <h2 id="neon-architecture" className="text-lg font-semibold tracking-tight">
          Compute on your server. History in your bucket.
        </h2>
        <Badge tone="busy">Preview</Badge>
      </div>
      <p className="max-w-prose text-sm text-muted-foreground">
        Postgres runs on any server you connect while WAL segments archive continuously to your S3 bucket — replace the
        box without losing a transaction.
      </p>
      <div className="grid gap-3 lg:grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] lg:items-stretch">
        <Plane title="Ephemeral compute" eyebrow="Droplet · your server" mark="bg-busy" items={COMPUTE} />
        <div
          aria-hidden="true"
          className="flex items-center justify-center gap-2 py-1 text-xs font-medium tracking-wide text-accent uppercase lg:flex-col lg:px-1"
        >
          <span className="rounded-md border border-border bg-muted px-2 py-1 text-muted-foreground">WAL archive</span>
          <span className="lg:hidden">↓</span>
          <span className="hidden lg:inline">→</span>
        </div>
        <Plane title="Durable object storage" eyebrow="S3 WAL · your bucket" mark="bg-good" items={STORAGE} />
      </div>
    </section>
  );
}
