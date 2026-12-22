"use client";

// One curated marketplace template as a tailored detail card: category, exports, backup wiring,
// and operational status — not a generic container row.

import { type MarketplaceCatalogItem } from "@weft/sdk";
import { Badge } from "@weft/ui";

function statusTone(status: string): "good" | "busy" | "neutral" {
  switch (status) {
    case "available":
      return "good";
    case "coming_soon":
      return "busy";
    default:
      return "neutral";
  }
}

function statusLabel(status: string): string {
  switch (status) {
    case "available":
      return "Available";
    case "coming_soon":
      return "Coming soon";
    default:
      return status;
  }
}

/** Category-specific resource / ops line when the template has no exports or backup flags yet. */
function categoryFootprint(category: string): string {
  switch (category) {
    case "database":
      return "Runs on your server · durable storage in your bucket";
    case "auth":
      return "Identity service on your server · wires into project env";
    case "cache_queues":
      return "In-memory on your server · no durable volume required";
    case "object_storage":
      return "Object store on your disk · S3-compatible API";
    case "billing":
      return "Metering service on your server · Postgres-backed when linked";
    case "webhooks":
      return "Delivery worker on your server · retries and signing keys";
    case "analytics":
      return "Lightweight analytics on your server · first-party data";
    case "errors_uptime":
      return "Probe and ingest on your server · alerts via your mail";
    case "search":
      return "Search index on your server · HTTP API for apps";
    case "jobs_workflows":
      return "Worker on your server · queues beside your apps";
    case "realtime_utilities":
      return "Realtime / utility process on your server";
    case "ci_runners":
      return "Runner on your server · jobs stay in your network";
    default:
      return "Runs on a server you connect";
  }
}

function footprint(item: MarketplaceCatalogItem): string {
  const parts: string[] = [];
  if (item.exports.length > 0) parts.push(`Env: ${item.exports.join(", ")}`);
  if (item.backup_byo_s3) parts.push("BYO-S3 backup");
  if (item.backup_scheduled) parts.push("Scheduled");
  if (item.backup_restore) parts.push("One-click restore");
  if (parts.length === 0) return categoryFootprint(item.category);
  return parts.join(" · ");
}

/** Tailored catalog entry: status, env injection, and backup contract at a glance. */
export function MarketplaceCatalogCard({
  item,
  hideStatus = false,
}: {
  item: MarketplaceCatalogItem;
  /** When true, skip the status badge (e.g. inside a Coming soon section). */
  hideStatus?: boolean;
}) {
  return (
    <article
      aria-labelledby={`catalog-${item.id}`}
      className="min-w-0 rounded-lg border border-border bg-card p-4 sm:p-5"
    >
      <div className="flex flex-wrap items-baseline gap-x-2 gap-y-1">
        <h3 id={`catalog-${item.id}`} className="text-base font-semibold tracking-tight text-foreground">
          {item.name}
        </h3>
        {!hideStatus ? <Badge tone={statusTone(item.status)}>{statusLabel(item.status)}</Badge> : null}
        {item.recommended ? <Badge tone="accent">Recommended</Badge> : null}
        <span className="text-xs text-muted-foreground">{item.category_label}</span>
      </div>
      <p className="mt-2 max-w-prose text-sm text-muted-foreground">{item.summary}</p>
      <p className="mt-3 text-xs text-foreground">
        {item.exports.length > 0 ? (
          <>
            Env:{" "}
            {item.exports.map((name, index) => (
              <span key={name}>
                {index > 0 ? ", " : null}
                <span className="font-mono">{name}</span>
              </span>
            ))}
            {item.backup_byo_s3 || item.backup_scheduled || item.backup_restore
              ? ` · ${[
                  item.backup_byo_s3 ? "BYO-S3 backup" : null,
                  item.backup_scheduled ? "Scheduled" : null,
                  item.backup_restore ? "One-click restore" : null,
                ]
                  .filter(Boolean)
                  .join(" · ")}`
              : null}
          </>
        ) : (
          footprint(item)
        )}
      </p>
    </article>
  );
}
