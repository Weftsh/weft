// Copy for /marketplace. Kept beside content.ts so that file stays under the line limit.
// Catalog apps themselves come from src/data/marketplace-catalog.json (held to the Rust domain).

import type { Page } from "./content";

export const MARKETPLACE_PAGE = {
  path: "/marketplace",
  title: "Marketplace: apps for your servers, not open yet · Weft",
  description:
    "The self-hosted apps we are building for servers you own: Postgres, Valkey, Lago, Svix and more. None of them can be installed yet.",
} as const satisfies Page;

export const MARKETPLACE = {
  eyebrow: "Not open yet",
  headline: "Marketplace",
  lead: "Not open yet: none of these apps can be installed today. This is the list we are building, to run on servers you own. Until then, point your project at the database you already have.",
  visualCaption: "Planned: Postgres on your server, dumps in your bucket.",
  catalogTitle: "What we are building",
  catalogLead: "Every app on the list, and what it is for.",
  searchLabel: "Search apps",
  searchPlaceholder: "Search by name, category, or capability",
  categoryLabel: "Category",
  categoryAll: "All categories",
  empty: "No apps match that search.",
  available: "Available",
  comingSoon: "Coming soon",
  exportsLabel: "Wires into projects",
  configLabel: "Config",
  readDocs: "Read the docs",
  deployAvailable: "Sign in to deploy",
  deploySoon: "Sign in to browse",
  provisionHint: "Then provision with",
  openCode:
    "Weft Deploy is open code / source-available under FSL-1.1-ALv2. Marketplace apps will run on servers you bring, with no markup on them.",
  finalTitle: "Deploy your app while we build these",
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
