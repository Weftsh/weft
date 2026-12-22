"use client";

// The marketplace's catalog as an index, the same one weft.sh/marketplace shows: what an app needs, then what there is
// for it, a line each. Nothing else is known of an app that no server runs yet, so nothing else is said of it.

import { type MarketplaceCatalogItem } from "@weft/sdk";
import { Badge } from "@weft/ui";

/** The catalog by need, both in the catalog's own order. */
function byNeed(items: readonly MarketplaceCatalogItem[]): [need: string, apps: MarketplaceCatalogItem[]][] {
  const needs = new Map<string, MarketplaceCatalogItem[]>();
  for (const item of items) needs.set(item.category_label, [...(needs.get(item.category_label) ?? []), item]);
  return [...needs];
}

export function CatalogIndex({
  id,
  title,
  note,
  items,
}: {
  id: string;
  title: string;
  note?: string;
  items: readonly MarketplaceCatalogItem[];
}) {
  if (items.length === 0) return null;
  return (
    <section aria-labelledby={id} className="grid gap-3">
      <div className="grid gap-1">
        <h2 id={id} className="text-lg font-semibold tracking-tight">
          {title}
        </h2>
        {note ? <p className="text-sm text-muted-foreground">{note}</p> : null}
      </div>
      <div className="divide-y divide-border rounded-lg border border-border bg-card">
        {byNeed(items).map(([need, apps]) => (
          <div key={need} className="grid gap-x-6 gap-y-2 px-4 py-3.5 md:grid-cols-[9rem_minmax(0,1fr)]">
            <h3 className="text-sm text-muted-foreground">{need}</h3>
            <ul className="grid gap-3 sm:gap-2">
              {apps.map((app) => (
                <li key={app.id} className="grid gap-x-6 sm:grid-cols-[11rem_minmax(0,1fr)]">
                  <h4 className="flex flex-wrap items-baseline gap-2 text-sm font-medium">
                    {app.name}
                    {/* A word on what to pick, so only once it can be picked. */}
                    {app.recommended && app.status === "available" ? <Badge tone="accent">Recommended</Badge> : null}
                  </h4>
                  <p className="text-sm text-muted-foreground">{app.summary}</p>
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
    </section>
  );
}
