"use client";

// One app of the marketplace's catalog, in the catalog's own words: its name, what kind of thing it is and what it is for.
// Nothing else is known of an app that no server runs yet, so nothing else is said of it.

import { type MarketplaceCatalogItem } from "@weft/sdk";
import { Badge } from "@weft/ui";

export function MarketplaceCatalogCard({ item }: { item: MarketplaceCatalogItem }) {
  return (
    <li className="grid min-w-0 content-start gap-1 rounded-lg border border-border bg-card px-4 py-3">
      <div className="flex flex-wrap items-baseline gap-x-2 gap-y-1">
        <h3 className="text-sm font-semibold">{item.name}</h3>
        <span className="text-xs text-muted-foreground">{item.category_label}</span>
        {/* A word on what to pick, so only once it can be picked. */}
        {item.recommended && item.status === "available" ? <Badge tone="accent">Recommended</Badge> : null}
      </div>
      <p className="text-sm text-muted-foreground">{item.summary}</p>
    </li>
  );
}
