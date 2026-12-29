// The catalog of the day the first app can be installed: today's, with Self-Hosted Neon available, as the domain would
// write it (crates/contracts/src/site_marketplace_catalog.rs). Only the tests build the site from it.
import type { MarketplaceApp, MarketplaceCatalog } from "../src/data/marketplace";

export const available = (app: MarketplaceApp): MarketplaceApp => ({
  ...app,
  status: "available",
  status_label: "Available",
  provision: `weft marketplace provision ${app.id} <name>`,
});

export const firstAvailable = ({ apps }: MarketplaceCatalog): MarketplaceCatalog => ({
  apps: apps.map((app) => (app.id === "neon" ? available(app) : app)),
});
