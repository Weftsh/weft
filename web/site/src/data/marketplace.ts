// Typed view of the domain-held marketplace catalog JSON (decision 0208).
// Do not hand-edit marketplace-catalog.json; regenerate via weft-contracts.

import raw from "./marketplace-catalog.json" with { type: "json" };

export interface MarketplaceExport {
  name: string;
  summary: string;
}

export interface MarketplaceConfig {
  key: string;
  summary: string;
  required: boolean;
  default?: string;
}

export interface MarketplaceBackup {
  byo_s3: boolean;
  scheduled: boolean;
  restore: boolean;
}

export interface MarketplaceApp {
  id: string;
  name: string;
  summary: string;
  category: string;
  category_label: string;
  status: "available" | "coming_soon" | string;
  status_label: string;
  recommended: boolean;
  exports: MarketplaceExport[];
  config: MarketplaceConfig[];
  backup: MarketplaceBackup;
  highlights: string[];
  /** What a server must have free for it; absent while there is nothing to run. */
  memory_mb?: number;
  provision: string;
}

export interface MarketplaceCatalog {
  apps: MarketplaceApp[];
}

export const catalog = raw as MarketplaceCatalog;

export const isAvailable = (app: MarketplaceApp): boolean => app.status === "available";

/** Unique categories in catalog order (first appearance). */
export function categoriesOf(apps: readonly MarketplaceApp[]): { id: string; label: string }[] {
  const seen = new Set<string>();
  const out: { id: string; label: string }[] = [];
  for (const app of apps) {
    if (seen.has(app.category)) continue;
    seen.add(app.category);
    out.push({ id: app.category, label: app.category_label });
  }
  return out;
}
