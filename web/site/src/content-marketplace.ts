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
  headline: "Services for the servers you own",
  lead: "Your app needs a database, somewhere to sign people in, a queue. We are building these to run right beside it.",
  /** Said once, over the list, while nothing on it can be installed. */
  soon: "None can be installed yet. Postgres comes first.",
  drawing: {
    alt: "A server and a bucket drawn solid: your server, with your app on it, and your bucket. Dashed, as planned and not built: a Postgres 16 beside the app on the same server, joined to it by DATABASE_URL and to the bucket by its dumps.",
    caption: "Solid is yours already. Dashed is what we are building.",
  },
  ask: "Want one of these sooner, or one that is not here?",
  askLink: "Tell us on GitHub",
  askHref: "https://github.com/weftsh/weft/issues/new?title=Marketplace%3A%20",
  finalTitle: "Deploy your app while we build these",
  /** An app's own page, while it is planned and once it can be installed. */
  app: {
    list: "Marketplace",
    planTitle: "What is decided so far",
    planLead: "What it will do once it is here. Some of it may still change on the way.",
    planLink: "Read the whole decision →",
    planHref: "https://github.com/weftsh/weft/blob/main/docs/decisions/0214-marketplace-foundation.md",
    rowsTitle: "What it sets, and what it asks",
    startTitle: "Start one on your server",
    startNote: "Put a name of your own in place of <name>",
  },
} as const;
