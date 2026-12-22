"use client";

// The marketplace: curated services on your servers. Self-Hosted Neon is Coming soon until the
// agent runtime and live BYO-S3 backup land. Weft is open-code / source-available under FSL-1.1-ALv2.

import { type MarketplaceCatalogItem, type MarketplaceService } from "@weft/sdk";
import { Badge, Notice, Words } from "@weft/ui";

import { Shell } from "./session.tsx";
import {
  MarketplaceCatalogCard,
  MarketplaceNeonArchitecture,
  MarketplaceNeonTimeline,
  MarketplaceServiceCard,
} from "./tab-code.ts";
import { useOperation, type Read } from "./use-operation.ts";

function NeonFeature({ neon }: { neon: MarketplaceCatalogItem | undefined }) {
  if (!neon) return null;
  return (
    <section
      id="self-hosted-neon"
      aria-labelledby="self-hosted-neon-heading"
      className="grid gap-8 overflow-hidden rounded-lg border border-border bg-card p-4 sm:p-6"
    >
      <div className="grid max-w-prose gap-2">
        <div className="flex flex-wrap items-baseline gap-x-3 gap-y-2">
          <h2 id="self-hosted-neon-heading" className="text-xl font-semibold tracking-tight">
            Self-Hosted Neon
          </h2>
          <Badge tone="busy">Coming soon</Badge>
          {neon.recommended ? <Badge tone="accent">Recommended</Badge> : null}
        </div>
        <p className="text-sm text-muted-foreground">{neon.summary}</p>
        <p className="text-xs text-muted-foreground">
          Preview only — provisioning and live WAL archiving to your S3 bucket are coming soon.
        </p>
        <ul className="mt-1 flex flex-wrap gap-2 text-xs">
          {neon.exports.map((name) => (
            <li key={name}>
              <Badge tone="neutral">
                <span className="font-mono">{name}</span>
              </Badge>
            </li>
          ))}
          {neon.backup_byo_s3 ? (
            <li>
              <Badge tone="good">BYO-S3</Badge>
            </li>
          ) : null}
          {neon.backup_restore ? (
            <li>
              <Badge tone="good">Restore</Badge>
            </li>
          ) : null}
        </ul>
      </div>
      <MarketplaceNeonArchitecture />
      <MarketplaceNeonTimeline />
    </section>
  );
}

function CatalogGrid({ read }: { read: Read<readonly MarketplaceCatalogItem[]> }) {
  if (read.error) return <Notice tone="error">{read.error.message}</Notice>;
  if (!read.data) {
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading catalog…
      </p>
    );
  }
  const available = read.data.filter((item) => item.status === "available");
  // Neon already has the featured detail above — keep the lower grid for the rest of the roadmap.
  const coming = read.data.filter((item) => item.status === "coming_soon" && item.id !== "neon");
  return (
    <div className="grid gap-8">
      {available.length > 0 ? (
        <section aria-labelledby="marketplace-available" className="grid gap-3">
          <h2 id="marketplace-available" className="text-lg font-semibold tracking-tight">
            Available
          </h2>
          <ul className="grid gap-3 sm:grid-cols-2">
            {available.map((item) => (
              <li key={item.id} className="min-w-0">
                <MarketplaceCatalogCard item={item} />
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      <section aria-labelledby="marketplace-coming" className="grid gap-3">
        <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
          <h2 id="marketplace-coming" className="text-lg font-semibold tracking-tight">
            Coming soon
          </h2>
          <p className="text-xs text-muted-foreground">
            Planned templates — env and backup contracts shown ahead of launch.
          </p>
        </div>
        <ul className="grid gap-3 sm:grid-cols-2">
          {coming.map((item) => (
            <li key={item.id} className="min-w-0">
              <MarketplaceCatalogCard item={item} hideStatus />
            </li>
          ))}
        </ul>
      </section>
    </div>
  );
}

function ServiceList({ read, team }: { read: Read<readonly MarketplaceService[]>; team: readonly string[] }) {
  if (read.error) return <Notice tone="error">{read.error.message}</Notice>;
  if (!read.data) {
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading services…
      </p>
    );
  }
  if (read.data.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        <Words text="No marketplace services yet. Self-Hosted Neon will appear here once it is provisioned on a server you connect." />
      </p>
    );
  }
  return (
    <div className="grid gap-4">
      {read.data.map((service) => (
        <MarketplaceServiceCard key={service.id} service={service} team={team} onChanged={read.reload} />
      ))}
    </div>
  );
}

function Marketplace() {
  const catalog = useOperation("marketplace.catalog", {});
  const services = useOperation("marketplace.list", {});
  const projects = useOperation("projects.list", {});
  const team = (projects.data ?? []).map((project) => project.name);
  const neon = catalog.data?.find((item) => item.id === "neon");

  return (
    <div className="grid gap-10">
      <div className="grid max-w-prose gap-1">
        <h1 className="text-2xl font-semibold tracking-tight">Marketplace</h1>
        <p className="text-sm text-muted-foreground">
          Managed-grade services on your own servers. Every template declares its env vars and BYO-S3 backup contract
          upfront.
        </p>
      </div>
      <NeonFeature neon={neon} />
      <section aria-labelledby="marketplace-yours" className="grid gap-3">
        <h2 id="marketplace-yours" className="text-lg font-semibold tracking-tight">
          Your services
        </h2>
        <ServiceList read={services} team={team} />
      </section>
      <CatalogGrid read={catalog} />
    </div>
  );
}

export function MarketplacePage() {
  return <Shell page="marketplace">{() => <Marketplace />}</Shell>;
}
