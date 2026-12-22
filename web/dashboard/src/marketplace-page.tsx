"use client";

// The marketplace (decision 0214): the team's own services first, then the catalog, all of it Coming soon until a server
// can run one. Weft is open-code / source-available under FSL-1.1-ALv2.

import { type MarketplaceCatalogItem, type MarketplaceService } from "@weft/sdk";
import { Notice, Words } from "@weft/ui";

import { later } from "./later.tsx";
import { MarketplaceCatalogCard } from "./marketplace-catalog-card.tsx";
import { Shell } from "./session.tsx";
import { useOperation, type Read } from "./use-operation.ts";

const MarketplaceServiceCard = later(() =>
  import("./marketplace-service-card.tsx").then((m) => m.MarketplaceServiceCard),
);

interface CatalogSectionProps {
  readonly id: string;
  readonly title: string;
  readonly note?: string;
  readonly items: readonly MarketplaceCatalogItem[];
}

function CatalogSection({ id, title, note, items }: CatalogSectionProps) {
  if (items.length === 0) return null;
  return (
    <section aria-labelledby={id} className="grid gap-3">
      <div className="grid gap-1">
        <h2 id={id} className="text-lg font-semibold tracking-tight">
          {title}
        </h2>
        {note ? <p className="text-sm text-muted-foreground">{note}</p> : null}
      </div>
      <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
        {items.map((item) => (
          <MarketplaceCatalogCard key={item.id} item={item} />
        ))}
      </ul>
    </section>
  );
}

function CatalogList({ read }: { read: Read<readonly MarketplaceCatalogItem[]> }) {
  if (read.error) return <Notice tone="error">{read.error.message}</Notice>;
  if (!read.data) {
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading catalog…
      </p>
    );
  }
  return (
    <>
      <CatalogSection
        id="marketplace-available"
        title="Available"
        items={read.data.filter((item) => item.status === "available")}
      />
      <CatalogSection
        id="marketplace-coming"
        title="Coming soon"
        note="None of these can be provisioned yet."
        items={read.data.filter((item) => item.status === "coming_soon")}
      />
    </>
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
        <Words text="None yet. To use a database you already have, set `DATABASE_URL` in a project's Variables." />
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
  return (
    <div className="grid gap-8">
      <div className="grid max-w-prose gap-1">
        <h1 className="text-2xl font-semibold tracking-tight">Marketplace</h1>
        <p className="text-sm text-muted-foreground">
          Databases and other services to run on your own servers, beside your apps.
        </p>
      </div>
      <section aria-labelledby="marketplace-yours" className="grid gap-3">
        <h2 id="marketplace-yours" className="text-lg font-semibold tracking-tight">
          Your services
        </h2>
        <ServiceList read={services} team={team} />
      </section>
      <CatalogList read={catalog} />
    </div>
  );
}

export function MarketplacePage() {
  return <Shell page="Marketplace">{() => <Marketplace />}</Shell>;
}
