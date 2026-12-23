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
    besideAlt: (name: string, by: string) =>
      `Your server drawn solid, with your app on it. Dashed, as planned and not built: ${name}, joined to your app by ${by}.`,
    outsideAlt: (name: string, by: string, outside: string) =>
      `Your server and ${outside} drawn solid. Dashed, as planned and not built: ${name} on that server, joined to ${outside} by ${by}.`,
    caption: "Solid is yours already. Dashed is what we are building.",
  },
  ask: "Want one of these sooner, or one that is not here?",
  askLink: "Tell us on GitHub",
  askHref: "https://github.com/weftsh/weft/issues/new?title=Marketplace%3A%20",
  finalTitle: "Deploy your app while we build these",
  /** /marketplace/<slug>: the plan for one app, said to be a plan before anything else on the page. */
  detail: {
    back: "All Marketplace apps",
    soon: "It cannot be installed yet. This page is what we are building.",
    fitTitle: "Why run it on your VPS",
    vsTitle: "Self-hosted vs. managed",
    techTitle: "What will run on your server",
    techLink: "What will run on your server →",
    stepsTitle: "How it will work on Weft",
    browseAll: "Browse all Marketplace apps →",
    runs: "Runs",
    footprint: "Footprint",
    storage: "Storage & backups",
    ports: "Ports & reachability",
    env: "Env vars",
    finalTitle: "Put your app on the server first",
  },
  /** On Neon's page alone: what to do today in its place, beside what the command for it printed. */
  today: {
    title: "The Postgres you have works today",
    body: "Weft runs no database for you, and a project does not need it to. Give it the address of the one you have, at a provider or on a server of yours. The command reads it from a file here, so it stays out of your shell's history. Set for production alone, it reaches no preview: give those a database of their own.",
    link: "Environment variables, in the guide →",
    terminal: "Your own database, set for a project",
  },
} as const;
