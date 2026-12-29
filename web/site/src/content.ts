// Every word the site says, in one place, from the PRD's "Marketing site" section and the mockups canvas
// (Marketing site page). One call to action, the same words everywhere: change it here, nowhere else.

import { MARKETPLACE_PAGE } from "./content-marketplace";
import { PRIVACY_PAGE } from "./content-privacy";
import { STARTER_PAGE } from "./content-starter";
import { SUPPORT_PAGE } from "./content-support";
import { TERMS_PAGE } from "./content-terms";
import { TOOL_PAGES } from "./content-tools";

/** The one primary call to action. */
export const CTA_LABEL = "Deploy with GitHub";
/** Beside every primary call to action. */
export const NO_CARD = "No card until your first app is live";
/** The only secondary path. */
export const MOVING_LABEL = "Moving from Vercel?";

export const SITE = {
  name: "Weft",
  url: "https://weft.sh",
} as const;

/** The picture a shared link shows, drawn from these words by `pnpm share-image` (scripts/share-image.mjs). */
export const SHARE_IMAGE = { path: "/og.png", width: 1200, height: 630 } as const;

/** Where links point; each can be set at build time (see `config.ts`). */
export const LINKS = {
  repo: "https://github.com/weftsh/weft",
  /** Where a question for us is asked in the open. */
  discussions: "https://github.com/weftsh/weft/discussions",
  /** PRD: "docs stay at /docs". */
  docs: "/docs",
  /** PRD: "a public changelog and roadmap" (decision 0110), kept in the repository. */
  changelog: "https://github.com/weftsh/weft/blob/main/CHANGELOG.md",
  roadmap: "https://github.com/weftsh/weft/blob/main/ROADMAP.md",
  license: "https://github.com/weftsh/weft/blob/main/LICENSE.md",
} as const;

export interface Page {
  path: string;
  title: string;
  description: string;
}

export const PAGES = {
  home: {
    path: "/",
    title: "Weft: Vercel simplicity on your own servers",
    description:
      "Push to GitHub, get a URL. Previews, rollbacks and autoscaling on servers you own. Open code (FSL-1.1-ALv2); $5 a month hosted, free to self-host.",
  },
  pricing: {
    path: "/pricing",
    title: "Pricing: pay your cloud, not a markup · Weft",
    description:
      "Your servers are billed by your cloud provider at their price. Weft is $5 a month including 2 servers, or free if you run it yourself.",
  },
  move: {
    path: "/move-from-vercel",
    title: "Move from Vercel to your own servers · Weft",
    description:
      "Keep your code and your vercel.json. Same push-to-deploy, previews and rollbacks, on servers you own, for $5 a month.",
  },
  docs: {
    path: "/docs",
    title: "Docs: using Weft and running it yourself · Weft",
    description:
      "How to deploy on your own servers with Weft, and how to run the whole platform yourself, with the commands that do each thing.",
  },
  quickStart: {
    path: "/docs/quick-start",
    title: "Quick start: from nothing to your first app live · Weft",
    description:
      "From nothing to your app open in a browser, step by step: on the hosted Weft with a server you bring, or all of Weft on a server of your own.",
  },
  guide: {
    path: "/docs/guide",
    title: "The Weft guide: servers, deploys, previews and more · Weft",
    description:
      "Everything Weft does, with the commands that do it: servers, deploys, previews, domains and HTTPS, scaling, logs, crons, jobs, files and tokens.",
  },
  selfHosting: {
    path: "/docs/self-hosting",
    title: "Self-hosting Weft: the whole platform on your servers · Weft",
    description:
      "Run Weft's control plane on a server of your own with one command, then add GitHub sign-in, DNS, email alerts and updates as you need them.",
  },
  ...TOOL_PAGES,
  hygiene: {
    path: "/server-hygiene",
    title: "Server hygiene & patch status · Weft",
    description:
      "Eight checks on your own server: updates, automatic updates, a pending restart, SSH passwords, firewall, disk space, certificates and Weft itself.",
  },
  starter: STARTER_PAGE,
  marketplace: MARKETPLACE_PAGE,
  privacy: PRIVACY_PAGE,
  terms: TERMS_PAGE,
  support: SUPPORT_PAGE,
} satisfies Record<string, Page>;

/** The header's links: as many as fit on one row beside the button at 1280px. The footer and /docs link the rest. */
export const NAV = [
  { label: "Pricing", href: PAGES.pricing.path },
  { label: "Marketplace", href: PAGES.marketplace.path },
  { label: "Move from Vercel", href: PAGES.move.path },
  { label: "Tools", href: PAGES.tools.path },
  { label: "Docs", href: LINKS.docs },
  { label: "GitHub", href: LINKS.repo },
] as const;

/** The end of every page. A new link goes under the heading a visitor would look for it. */
export const FOOTER = {
  line: "Your apps, woven across servers you own.",
  columns: [
    {
      title: "Product",
      links: [
        { label: "Pricing", href: PAGES.pricing.path },
        { label: "Marketplace", href: PAGES.marketplace.path },
        { label: "Starter", href: PAGES.starter.path },
        { label: "Move from Vercel", href: PAGES.move.path },
      ],
    },
    {
      title: "Learn",
      links: [
        { label: "Docs", href: LINKS.docs },
        { label: "Tools", href: PAGES.tools.path },
        { label: "Server hygiene", href: PAGES.hygiene.path },
      ],
    },
    {
      title: "Open code",
      links: [
        { label: "Source on GitHub", href: LINKS.repo },
        { label: "Changelog", href: LINKS.changelog },
        { label: "Roadmap", href: LINKS.roadmap },
      ],
    },
  ],
} as const;

export { TOOLS } from "./content-tools";
export { DOCS } from "./content-docs";
export { STARTER, STARTER_DOCS, STARTER_PAGE, STARTER_PUBLIC, STARTER_REPO } from "./content-starter";
export { MARKETPLACE_PAGE } from "./content-marketplace";

export const HOME = {
  badge: "Open code · Runs on any cloud",
  headline: ["Vercel simplicity.", "On your own servers."],
  lead: "Push to GitHub, get a URL. Previews, rollbacks and autoscaling on servers you own: DigitalOcean, Hetzner, Vultr or anything with SSH.",
  priceLine: "Free to self-host · $5/month hosted · " + NO_CARD,
  terminalTitle: "One push, as Weft reports it",
  /** The picture beside the headline: weft is the thread carried across the warp. */
  loom: {
    servers: ["ash-1", "oak-2", "elm-3", "yew-4"],
    apps: ["acme-web", "api", "docs"],
    alt: "Four servers drawn as the vertical threads of a loom, and three apps woven across them as horizontal threads, each with a knot on the server it runs on.",
    caption:
      "In weaving, the weft is the thread carried across the warp. Your servers are the warp; every app is a thread woven across them.",
  },
  deploys: ["Next.js", "Astro", "SvelteKit", "Node", "Static sites", "Dockerfiles"],
  runsOn: ["DigitalOcean", "Hetzner", "Vultr", "Any Linux server"],
  why: {
    title: "Why teams move to Weft",
    items: [
      {
        title: "Your cloud bill, not our markup",
        body: "Servers are billed by your cloud provider at their price. Weft is $5 a month on top, or free if you self-host.",
      },
      {
        title: "Nothing new to learn",
        body: "Push to deploy, previews per branch, one-click rollback. Your vercel.json already works.",
      },
      {
        title: "No lock-in, ever",
        body: "Open code under FSL-1.1-ALv2, your servers, your S3. If you leave, your apps keep running.",
      },
    ],
  },
  steps: {
    title: "Live in three steps",
    items: [
      {
        title: "Connect a server",
        body: "Add our key to any server, or connect DigitalOcean, Hetzner or Vultr and we create one.",
      },
      { title: "Pick a repo", body: "We detect the framework, functions, workers and cron jobs. No YAML." },
      { title: "Get a URL", body: "Every branch gets a protected preview. Servers scale up and down on their own." },
    ],
  },
  vercelJson: {
    title: "Your vercel.json already works",
    body: "Rewrites, redirects, headers and crons carry over as written. Frameworks that build for Vercel build for Weft. Anything we don't support gets a clear warning, never a silent skip.",
    link: "See how moving works →",
    /** A vercel.json, a few lines at a time, each with what Weft does with it. */
    file: "vercel.json",
    lines: [
      { code: "{", note: "" },
      {
        code: `  "rewrites": [{
    "source": "/blog/:slug",
    "destination": "/posts/:slug"
  }],`,
        note: "Served as written, by the router on your server",
      },
      {
        code: `  "crons": [{
    "path": "/api/digest",
    "schedule": "0 8 * * *"
  }],`,
        note: "Called at 08:00 UTC, once, however many replicas run",
      },
      {
        code: `  "headers": [{
    "source": "/(.*)",
    "headers": [{
      "key": "X-Frame-Options",
      "value": "DENY"
    }]
  }]`,
        note: "On every response",
      },
      { code: "}", note: "" },
    ],
  },
  bill: {
    title: "The whole bill, up front",
    body: "Your cloud bills you for servers at its price. Weft adds one small line, or none if you run it yourself.",
    link: "Compare plans →",
    receipt: {
      title: "Your month on Weft",
      lines: [
        { item: "Your servers", note: "billed by your cloud, at its price", amount: "at cost" },
        { item: "Weft, hosted", note: "2 servers included", amount: "$5.00" },
        { item: "Each server after that", note: "", amount: "$3.00" },
        { item: "Markup on your compute", note: "", amount: "$0.00" },
      ],
      footer: "Or run Weft yourself, free",
    },
  },
  faqTitle: "Questions",
  /** The five objections the PRD names: security, Weft disappearing, DigitalOcean, Next.js, total cost. */
  faq: [
    {
      q: "Is it safe to give you SSH access?",
      a: "We use SSH once to install. After that an agent on your server connects out to us, so no inbound ports stay open. Revoke our key any time. Weft reads whether the server needs updates or a reboot and tells you; installing them stays with you.",
    },
    {
      q: "What happens if Weft goes away?",
      a: "Your apps keep running on your servers. Weft is open code (source-available under FSL-1.1-ALv2), so you can read it and run the control plane yourself.",
    },
    {
      q: "Do I need a DigitalOcean account?",
      a: "No. Use any server with SSH, or connect DigitalOcean, Hetzner or Vultr so we can add servers for you.",
    },
    {
      q: "Will my Next.js app work?",
      a: "Yes, along with Astro, SvelteKit, Node and anything with a Dockerfile. Your vercel.json carries over.",
    },
    {
      q: "What will I pay in total?",
      a: "Your cloud provider's price for the servers you use, plus $5 a month for Weft (2 servers included, $3 each after).",
    },
  ],
  final: "Ship your first app in about 5 minutes",
};

export const PRICING = {
  headline: "Pay your cloud. Not a markup.",
  lead: "Your servers are billed by your cloud provider at their price. Weft is a small flat fee on top, or free if you run it yourself.",
  plans: [
    {
      id: "self-host",
      name: "Self-host",
      price: "Free",
      unit: "",
      badge: "",
      body: "Run the control plane and agent on your own server with one command.",
      features: ["Every deploy feature", "Bring your own servers and S3", "Community support"],
      action: { label: "Read the install guide", href: LINKS.docs, primary: false },
    },
    {
      id: "hosted",
      name: "Hosted",
      price: "$5",
      unit: " /month",
      badge: "",
      body: "Includes 2 servers. $3 a month for each extra server. We run the control plane.",
      features: [
        "Everything in Self-host",
        "Free app subdomains and DNS",
        "Autoscaling on DigitalOcean, Hetzner, Vultr",
        "Control plane updates handled",
      ],
      action: { label: CTA_LABEL, href: "", primary: true },
    },
    {
      id: "teams",
      name: "Teams",
      // No Teams price is decided and no address is published to ask at: said as it is, never an invented price.
      price: "No price yet",
      unit: "",
      badge: "",
      body: "For companies that need single sign-on. It is not built yet: tell us what you would need from it.",
      features: ["Everything in Hosted, the activity log included", "Not built yet: SAML sign-in and SCIM"],
      action: { label: "Ask on GitHub Discussions", href: LINKS.discussions, primary: false },
    },
  ],
  faqTitle: "Pricing questions",
  faq: [
    {
      q: "Do autoscaled servers count?",
      // Decision 0087: every connected server counts, and Stripe prorates each change to the second.
      a: "Yes, like any server: $3 a month each after your first two, prorated to the second. One the autoscaler runs for six hours costs about 2.5 cents.",
    },
    {
      q: "Who bills me for the servers?",
      a: "Your cloud provider, directly, at their price. Weft never marks up compute.",
    },
    {
      q: "Can I switch from hosted to self-host?",
      a: "Yes. It is the same open-code software (source-available under FSL-1.1-ALv2), and your apps never leave your servers.",
    },
  ],
};

export const MOVE = {
  eyebrow: "Moving from Vercel",
  headline: "Keep your code. Keep your vercel.json. Move to servers you own.",
  lead: "Same push-to-deploy, previews and rollbacks. Your cloud bills you for servers at its price, and Weft is $5 a month.",
  stepsTitle: "How the move works",
  steps: [
    { title: "Sign in with GitHub", body: "Pick the same repos you deploy on Vercel." },
    { title: "Connect a server or cloud", body: "Any server with SSH, or DigitalOcean, Hetzner or Vultr." },
    {
      title: "Import from Vercel",
      body: "Paste a Vercel token. Settings, domains and variables come across, and Weft lists what could not.",
    },
    { title: "Switch DNS", body: "Test on a preview URL first, then point your domain when you're ready." },
  ],
  carriesTitle: "What carries over",
  carries: [
    { from: "rewrites, redirects, headers", on: "Work as written", muted: false },
    { from: "crons", on: "Become cron jobs on the same schedule", muted: false },
    { from: "Build settings and framework", on: "Work as written", muted: false },
    { from: "Preview deployments", on: "Every branch, protected with GitHub sign-in", muted: false },
    { from: "Functions, middleware, image optimization", on: "Run on your own server", muted: false },
    {
      from: "Environment variables",
      on: "Copied, except sensitive ones: Vercel never shows their values, so you set those again",
      muted: false,
    },
    {
      from: "regions, function memory",
      on: "Not needed: servers scale automatically. You'll see a note, not an error.",
      muted: true,
    },
  ],
  final: "Try it on one project today",
  finalNote: "Your Vercel project keeps running until you switch DNS",
};

/** What an address with no page answers: a 404 of the site's own. No page of `PAGES`, so nothing lists or links it. */
export const NOT_FOUND = {
  page: {
    path: "/404",
    title: "Page not found · Weft",
    description:
      "There is no page at this address on weft.sh. The home page, the docs and the tools are one click away.",
  } satisfies Page,
  headline: "There is no page here",
  lead: "The address may be mistyped, or the page may have moved. These are still where they were:",
  links: [
    { label: "Home", href: PAGES.home.path },
    { label: "Docs", href: PAGES.docs.path },
    { label: "Tools", href: PAGES.tools.path },
  ],
};

/** Social proof ships empty and fills only with real logos, quotes and counts: nothing invented (PRD). */
export const PROOF: { logos: { name: string; src: string }[]; quotes: { text: string; who: string }[] } = {
  logos: [],
  quotes: [],
};

/**
 * A/B tests run on PostHog feature flags. A flag's payload `{"text": "..."}` replaces the words of every
 * element tagged with it, so a variant is set up in PostHog without a deploy; without a payload, the words
 * above stay.
 */
export const EXPERIMENTS = {
  heroHeadline: "hero-headline",
  ctaLabel: "cta-label",
} as const;

/** The event every call to action sends. */
export const CTA_EVENT = "cta_click";
