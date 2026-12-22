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
  eyebrow: "Apps for your servers",
  headline: "Marketplace",
  lead: "Not open yet: none of these apps can be installed today. This is the list we are building, to run on servers you own. Until then, point your project at the database you already have.",
  drawing: {
    alt: "A server and a bucket drawn solid: your server, with your app on it, and your bucket. Dashed, as planned and not built: a Postgres 16 beside the app on the same server, joined to it by DATABASE_URL and to the bucket by its dumps.",
    caption: "Solid is yours already. Dashed is the plan: Postgres on your server, dumps in your bucket.",
  },
  catalogTitle: "What we are building",
  catalogLink: "See the list →",
  catalogLead: "Every app on the list, and what it is for. Where more is decided than that, it has a page.",
  searchLabel: "Search apps",
  searchPlaceholder: "Search by name, category, or capability",
  categoryLabel: "Category",
  categoryAll: "All categories",
  empty: "No apps match that search.",
  exportsLabel: "Wires into projects",
  openCode:
    "Weft Deploy is open code / source-available under FSL-1.1-ALv2. Marketplace apps will run on servers you bring, with no markup on them.",
  finalTitle: "Deploy your app while we build these",
  /** An app's own page, while it is planned and once it can be installed. */
  app: {
    back: "← The whole list",
    morePlanned: "What is planned for",
    more: "How to run",
    planTitle: "What is decided so far",
    planLead: "Written down before any of it is built, so it may still change on the way.",
    planLink: "Read the whole decision →",
    planHref: "https://github.com/weftsh/weft/blob/main/docs/decisions/0214-marketplace-foundation.md",
    rowsTitle: "What it sets, and what it asks",
    startTitle: "Start one on your server",
    startNote: "Put a name of your own in place of <name>",
  },
} as const;
