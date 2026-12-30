"use client";

// The marketplace (decision 0214): the team's own services first, each read again while it starts or is backed up, then the
// catalog: what can be installed, and what is Coming soon. Weft is open-code / source-available under FSL-1.1-ALv2.

import { type MarketplaceCatalogItem, type MarketplaceService } from "@weft/sdk";
import { Words } from "@weft/ui";

import { later } from "./later.tsx";
import { CatalogIndex } from "./marketplace-catalog.tsx";
import { untilSettled } from "./marketplace-words.ts";
import { NotRead, Old, useUnanswered } from "./old-answer.tsx";
import { Shell } from "./session.tsx";
import { useOperation, type Read } from "./use-operation.ts";

const MarketplaceServiceCard = later(() =>
  import("./marketplace-service-card.tsx").then((m) => m.MarketplaceServiceCard),
);

function CatalogList({
  read,
  onInstalled,
}: {
  read: Read<readonly MarketplaceCatalogItem[]>;
  onInstalled: () => void;
}) {
  if (read.error) return <NotRead read={read} what="the catalog" />;
  if (!read.data) {
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading catalog…
      </p>
    );
  }
  return (
    <>
      <CatalogIndex
        id="marketplace-available"
        title="Available"
        items={read.data.filter((item) => item.status === "available")}
        onInstalled={onInstalled}
      />
      <CatalogIndex
        id="marketplace-coming"
        title="Coming soon"
        note="None can be installed yet."
        items={read.data.filter((item) => item.status === "coming_soon")}
      />
    </>
  );
}

function ServiceList({ read, team }: { read: Read<readonly MarketplaceService[]>; team: readonly string[] }) {
  const going = useUnanswered(read);
  const services = read.last?.data;
  if (!services) {
    if (read.error) return <NotRead read={read} what="the services" />;
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading services…
      </p>
    );
  }
  return (
    <div className="grid gap-4">
      <Old of={going} what="This list is" reads="the services" />
      {services.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          <Words text="None yet. To use a database you already have, set `DATABASE_URL` in a project's Variables." />
        </p>
      ) : null}
      {services.map((service) => (
        <MarketplaceServiceCard key={service.id} service={service} team={team} onChanged={read.reload} />
      ))}
    </div>
  );
}

function Marketplace() {
  const catalog = useOperation("marketplace.catalog", {});
  const services = useOperation("marketplace.list", {}, untilSettled);
  const projects = useOperation("projects.list", {}, undefined, { drawn: false });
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
      <CatalogList read={catalog} onInstalled={services.reload} />
    </div>
  );
}

export function MarketplacePage() {
  return <Shell page="Marketplace">{() => <Marketplace />}</Shell>;
}
