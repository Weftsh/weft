// Copy for /marketplace. Kept beside content.ts so that file stays under the line limit.
// Catalog apps themselves come from src/data/marketplace-catalog.json (held to the Rust domain).

import type { Page } from "./content";
import { isAvailable, type MarketplaceApp } from "./data/marketplace";

const NONE_YET =
  "The databases, sign-in, queues and search we are building for servers you own, starting with Postgres. None can be installed yet.";

export const MARKETPLACE_PAGE = {
  path: "/marketplace",
  title: "Marketplace: services for the servers you own · Weft",
  description: NONE_YET,
} as const satisfies Page;

/** What the list, its description and llms.txt say of the whole catalog, by which of `apps` can be installed. */
export function marketplaceWords(apps: readonly MarketplaceApp[]) {
  const open = apps.filter(isAvailable).map((app) => app.name);
  if (open.length === 0) {
    return {
      description: NONE_YET,
      lead: "Your app needs a database, somewhere to sign people in, a queue. We are building these to run right beside it.",
      status: "None can be installed yet. Postgres comes first.",
      finalTitle: "Deploy your app while we build these",
      forAgents:
        "the databases, sign-in, queues and search being built to run on your own servers, Postgres first; none can be installed yet; the plan for each is at",
    };
  }
  const names = new Intl.ListFormat("en-GB").format(open);
  return {
    description: `Databases, sign-in, queues and search for servers you own. ${names} can be installed today, and the others are planned.`,
    lead: "Your app needs a database, somewhere to sign people in, a queue. We are putting these right beside it, one after another.",
    status: `${names} can be installed today. The others are planned.`,
    finalTitle: "Deploy the app these run beside",
    forAgents: `databases, sign-in, queues and search to run on your own servers; ${names} can be installed today, and the others are planned; what each needs and does is at`,
  };
}

/** The list's page. Made by whoever has the catalog: every page's script reads content.ts, and must not carry it. */
export const marketplacePage = (apps: readonly MarketplaceApp[]): Page => ({
  ...MARKETPLACE_PAGE,
  description: marketplaceWords(apps).description,
});

export const MARKETPLACE = {
  headline: "Services for the servers you own",
  drawing: {
    alt: "A server and a bucket drawn solid: your server, with your app on it, and your bucket. Dashed, as planned and not built: a Postgres 16 beside the app on the same server, joined to it by DATABASE_URL and to the bucket by its dumps.",
    besideAlt: (name: string, by: string) =>
      `Your server drawn solid, with your app on it. Dashed, as planned and not built: ${name}, joined to your app by ${by}.`,
    outsideAlt: (name: string, by: string, outside: string) =>
      `Your server and ${outside} drawn solid. Dashed, as planned and not built: ${name} on that server, joined to ${outside} by ${by}.`,
    caption: "Solid is yours already. Dashed is what we are building.",
    /** The same drawings of an app that can be installed: all of it solid. */
    available: {
      alt: "Your server, with your app on it and a Postgres 16 beside the app, joined to it by DATABASE_URL and to your bucket by its dumps.",
      besideAlt: (name: string, by: string) =>
        `Your server, with your app on it and ${name} beside the app, joined to it by ${by}.`,
      outsideAlt: (name: string, by: string, outside: string) =>
        `Your server, with ${name} on it, joined to ${outside} by ${by}.`,
      caption: "None of it runs on a server of ours.",
    },
  },
  ask: "Want one of these sooner, or one that is not here?",
  askLink: "Tell us on GitHub",
  askHref: "https://github.com/weftsh/weft/issues/new?title=Marketplace%3A%20",
  /** /marketplace/<slug>: one app, said to be a plan before anything else on the page while it is one. */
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
    /** In place of the same names above once the app can be installed. */
    available: {
      soon: (memory: string) => `Available. It needs a server Weft is installed on, with ${memory} of memory free.`,
      techTitle: "What runs on your server",
      techLink: "What runs on your server →",
      stepsTitle: "How it works on Weft",
    },
    link: "weft marketplace link <name> <project>",
    processes: "A server that runs apps as plain processes, or under gVisor, takes no service.",
  },
  /** On Neon's page alone: what to do today in its place, beside what the command for it printed. */
  today: {
    title: "The Postgres you have works today",
    body: "Weft runs no database for you, and a project does not need it to. Give it the address of the one you have, at a provider or on a server of yours. The command reads it from a file here, so it stays out of your shell's history. Set for production alone, it reaches no preview: give those a database of their own.",
    link: "Environment variables, in the guide →",
    terminal: "Your own database, set for a project",
    /** In place of the same names above once Self-Hosted Neon can be installed. */
    available: {
      title: "Or keep the Postgres you have",
      body: "A project does not need this one. Give it the address of yours, at a provider or on a server of your own. The command reads it from a file here, so it stays out of your shell's history. Set for production alone, it reaches no preview: give those a database of their own.",
    },
  },
} as const;
