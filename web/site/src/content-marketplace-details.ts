// Deep docs for each /marketplace/<slug> page. Catalog identity stays in marketplace-catalog.json;
// per-app fit / ops / how-to copy lives in content-marketplace-apps.ts.

import type { Page } from "./content";
import type { MarketplaceApp } from "./data/marketplace";
import { MARKETPLACE_DETAILS } from "./content-marketplace-apps";

export interface MarketplaceDetail {
  /** SEO description (70–160 chars); titles come from marketplaceAppPage(). */
  description: string;
  /** Hero pitch under the catalog summary. */
  pitch: string;
  /** Why this fits a boring-VPS Weft stack. */
  fit: string;
  /** Honest comparison vs managed alternatives. */
  vsManaged: string;
  technical: {
    runs: string;
    footprint: string;
    storage: string;
    ports: string;
    env: string;
  };
  steps: { title: string; body: string }[];
}

export function detailFor(id: string): MarketplaceDetail {
  const detail = MARKETPLACE_DETAILS[id];
  if (!detail) {
    throw new Error(`missing marketplace detail copy for catalog id ${id}`);
  }
  return detail;
}

/** Page meta for a catalog app; kept out of PAGES so site-wide sweeps stay fast. */
export function marketplaceAppPage(app: MarketplaceApp): Page {
  const detail = detailFor(app.id);
  const title = `${app.name} · Weft Marketplace`.slice(0, 65);
  return {
    path: `/marketplace/${app.id}`,
    title,
    description: detail.description,
  };
}

export function marketplaceAppPages(apps: readonly MarketplaceApp[]): Page[] {
  return apps.map(marketplaceAppPage);
}
