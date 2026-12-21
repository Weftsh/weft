"use client";

// The marketplace (decision 0214): browse curated templates. Self-Hosted Neon is Coming soon until
// Phase 2 wires the agent runtime and live BYO-S3 backup. Weft is open-code / source-available
// under FSL-1.1-ALv2.

import { type MarketplaceCatalogItem, type MarketplaceService } from "@weft/sdk";
import { Card, Notice, Words } from "@weft/ui";

import { later } from "./later.tsx";
import { Shell } from "./session.tsx";
import { useOperation, type Read } from "./use-operation.ts";

const MarketplaceServiceCard = later(() =>
  import("./marketplace-service-card.tsx").then((m) => m.MarketplaceServiceCard),
);

function CatalogList({ read }: { read: Read<readonly MarketplaceCatalogItem[]> }) {
  if (read.error) return <Notice tone="error">{read.error.message}</Notice>;
  if (!read.data) {
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading catalog…
      </p>
    );
  }
  const available = read.data.filter((item) => item.status === "available");
  const coming = read.data.filter((item) => item.status === "coming_soon");
  return (
    <div className="grid gap-6">
      <section aria-labelledby="marketplace-available" className="grid gap-3">
        <h2 id="marketplace-available" className="text-lg font-semibold tracking-tight">
          Available
        </h2>
        {available.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            Nothing to provision yet. Self-Hosted Neon and the rest of the catalog are Coming soon until Phase 2.
          </p>
        ) : (
          <ul className="grid gap-2">
            {available.map((item) => (
              <li key={item.id} className="text-sm">
                <span className="font-medium">{item.name}</span>
                {item.recommended ? " · recommended" : null}
                <span className="text-muted-foreground"> — {item.summary}</span>
              </li>
            ))}
          </ul>
        )}
      </section>
      <section aria-labelledby="marketplace-coming" className="grid gap-3">
        <h2 id="marketplace-coming" className="text-lg font-semibold tracking-tight">
          Coming soon
        </h2>
        <ul className="grid gap-2">
          {coming.map((item) => (
            <li key={item.id} className="text-sm text-muted-foreground">
              <span className="font-medium text-foreground">{item.name}</span>
              {item.recommended ? " · recommended" : null}
              <span> — {item.summary}</span>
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
      <Card>
        <p className="text-sm">
          <Words text="No marketplace services yet. Self-Hosted Neon will provision here once Phase 2 lands the agent runtime." />
        </p>
      </Card>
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
  return (
    <div className="grid gap-8">
      <div className="grid max-w-prose gap-1">
        <h1 className="text-2xl font-semibold tracking-tight">Marketplace</h1>
        <p className="text-sm text-muted-foreground">
          Curated services on your servers. Self-Hosted Neon (Coming soon) will wire DATABASE_URL into a project and
          back up to your own S3 bucket.
        </p>
      </div>
      <ServiceList read={services} team={team} />
      <CatalogList read={catalog} />
    </div>
  );
}

export function MarketplacePage() {
  return <Shell>{() => <Marketplace />}</Shell>;
}
