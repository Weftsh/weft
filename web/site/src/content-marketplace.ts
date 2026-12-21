// Copy for /marketplace. Kept beside content.ts so that file stays under the line limit.
// Catalog apps themselves come from src/data/marketplace-catalog.json (held to the Rust domain).

import type { Page } from "./content";

export const MARKETPLACE_PAGE = {
  path: "/marketplace",
  title: "Marketplace: curated apps on your servers · Weft",
  description:
    "Browse curated self-hosted apps for Weft Deploy: Self-Hosted Neon Postgres with BYO-S3 backup, Valkey, Lago, Svix, and more. Provision on servers you own.",
} as const satisfies Page;

export const MARKETPLACE = {
  headline: "Marketplace",
  lead: "Curated apps that run on your servers. Link them into a project and Weft wires the env vars; stateful ones back up to your own S3.",
  searchLabel: "Search apps",
  searchPlaceholder: "Search by name, category, or capability",
  categoryLabel: "Category",
  categoryAll: "All categories",
  empty: "No apps match that search.",
  available: "Available",
  comingSoon: "Coming soon",
  recommended: "Recommended",
  exportsLabel: "Wires into projects",
  configLabel: "Config",
  deployAvailable: "Sign in to deploy",
  deploySoon: "Sign in to browse",
  provisionHint: "Then provision with",
  openCode:
    "Weft Deploy is open code / source-available under FSL-1.1-ALv2. Marketplace apps run on servers you bring; Weft never marks them up as managed SaaS.",
  finalTitle: "Provision on your own servers",
} as const;
