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
  eyebrow: "Marketplace",
  headline: ["Your stack.", "On your servers."],
  lead: "Curated apps that run beside the projects you deploy. Link them in; Weft wires the env vars. Stateful services back up to S3 you already own — not another managed markup.",
  heroNote: "Open code · FSL-1.1-ALv2 · you keep the VPS",
  visualCaption: "Self-Hosted Neon: Postgres on the droplet, WAL and dumps in your bucket.",
  catalogTitle: "Everything in the catalog",
  catalogLead: "Pick a service to see its VPS footprint, injected env vars, and S3 backup path.",
  searchLabel: "Search apps",
  searchPlaceholder: "Search by name, category, or capability",
  categoryLabel: "Category",
  categoryAll: "All categories",
  empty: "No apps match that search.",
  available: "Available",
  comingSoon: "Coming soon",
  recommended: "Recommended",
  exportsLabel: "Wires",
  configLabel: "Config",
  readDocs: "Read the docs",
  deployAvailable: "Sign in to deploy",
  deploySoon: "Sign in to browse",
  provisionHint: "Then provision with",
  openCode:
    "Weft Deploy is open code / source-available under FSL-1.1-ALv2. Marketplace apps run on servers you bring; Weft never marks them up as managed SaaS.",
  finalTitle: "Provision on your own servers",
  detail: {
    fitTitle: "Why run it on your VPS",
    vsTitle: "Self-hosted vs. managed",
    techTitle: "What runs on your server",
    stepsTitle: "Getting started on Weft",
    back: "← All Marketplace apps",
    techLink: "What runs on your server →",
    browseAll: "Browse all Marketplace apps →",
    runs: "Runs",
    footprint: "Footprint",
    storage: "Storage & backups",
    ports: "Ports & reachability",
    env: "Env vars",
  },
} as const;
