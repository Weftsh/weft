// Copy for /marketplace. Kept beside content.ts so that file stays under the line limit.
// Catalog apps themselves come from src/data/marketplace-catalog.json (held to the Rust domain).

import type { Page } from "./content";

export const MARKETPLACE_PAGE = {
  path: "/marketplace",
  title: "Marketplace: services for the servers you own · Weft",
  description:
    "The databases, sign-in, queues and search we are building for servers you own, starting with Postgres. None can be installed yet.",
} as const satisfies Page;

export const MARKETPLACE = {
  headline: "Marketplace",
  lead: "Your app needs a database, somewhere to sign people in, a queue. We are building these to run beside it, on the servers you already have.",
  /** Said once, over the list, while nothing on it can be installed. */
  soon: "None can be installed yet. Postgres comes first.",
  drawing: {
    alt: "A server and a bucket drawn solid: your server, with your app on it, and your bucket. Dashed, as planned and not built: a Postgres 16 beside the app on the same server, joined to it by DATABASE_URL and to the bucket by its dumps.",
    caption:
      "Solid is yours already. Dashed is what we are building: Postgres on your server, its dumps in your bucket.",
  },
  searchLabel: "Search apps",
  searchPlaceholder: "Postgres, queues, Sentry",
  empty: "Nothing on the list matches that.",
  start: "Sign in to deploy",
  ask: "Which of these would you run first?",
  askLink: "Tell us on GitHub",
  askHref: "https://github.com/weftsh/weft/issues/new?title=Marketplace%3A%20",
  finalTitle: "Deploy your app while we build these",
} as const;
