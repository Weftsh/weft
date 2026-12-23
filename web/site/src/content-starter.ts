// Copy for /starter (Weft Nx monorepo starter). Kept beside content.ts so that file stays under the line limit.
// Facts are the starter's own (Weftsh/weft-starter). The starter is MIT; Weft Deploy itself stays open-code / FSL-1.1-ALv2.

export const STARTER_REPO = "https://github.com/Weftsh/weft-starter";

/**
 * Whether anyone can open that repository. GitHub answers 404 to a visitor for as long as it is private, so until it is
 * made public the page says so and offers no link and no clone. Set it true the day the repository is public.
 */
export const STARTER_PUBLIC: boolean = false;

/** Page meta for /starter (kept here so content.ts stays under the line limit). */
export const STARTER_PAGE = {
  path: "/starter",
  title: "Nx monorepo starter for Weft · Weft",
  description:
    "One repository, three projects on Weft: a Vite and React site, a Hono API and a BullMQ worker, each built from its own Dockerfile.",
} as const;

/** Listed under Docs → Guides (kept here so content.ts stays under the line limit). */
export const STARTER_DOCS = {
  name: "Nx monorepo starter",
  href: "/starter",
  body: "A Vite and React site, a Hono API and a BullMQ worker in one repository, and the commands that deploy all three.",
} as const;

export const STARTER = {
  eyebrow: "Nx monorepo starter",
  headline: "Web, API and worker. One repository.",
  lead: "A Vite and React site, a Hono API and a BullMQ worker in one Nx workspace. On Weft each is a project of its own, built from its own Dockerfile.",
  cloneLabel: "Clone on GitHub",
  commandsLabel: "See the commands →",
  /** Said for as long as nobody can open it. */
  notPublic:
    "The starter's repository is not public yet. Until it is, the commands below are for one of your own, laid out the same way.",
  licence: "The starter is MIT-licensed. Weft Deploy itself is open code (source-available under FSL-1.1-ALv2).",
  listTitle: "Three projects, one repository",
  appsTitle: "What is in it",
  apps: [
    {
      path: "apps/web",
      title: "Web",
      body: "The site, built by Vite and served by nginx. Its Dockerfile says which port, and Weft sends visitors there.",
    },
    {
      path: "apps/api",
      title: "API",
      body: "Hono, with its data in Postgres and its sessions in Valkey. It answers /healthz.",
    },
    {
      path: "apps/worker",
      title: "Worker",
      body: "BullMQ, taking jobs from the same Valkey. It opens no port, so its project is set to run a worker alone.",
    },
  ],
  deployTitle: "Deploy all three with the CLI",
  deployLead: STARTER_PUBLIC
    ? "Fork the starter first, so your projects deploy your own copy, and put its name in place of YOUR-LOGIN/YOUR-REPO."
    : "Put your own repository in place of YOUR-LOGIN/YOUR-REPO, and each app's own Dockerfile.",
  file: "In a terminal, once a server is connected",
  /** The commands, a few lines at a time, each with what it does. */
  commands: [
    {
      code: `$ weft login
$ weft projects create web --repo YOUR-LOGIN/YOUR-REPO --dockerfile apps/web/Dockerfile
$ weft projects create api --repo YOUR-LOGIN/YOUR-REPO --dockerfile apps/api/Dockerfile
$ weft projects create worker --repo YOUR-LOGIN/YOUR-REPO --dockerfile apps/worker/Dockerfile`,
      note: "One project for each app",
    },
    {
      code: "$ weft projects update worker --worker-only on",
      note: "Weft waits for no port and checks no address",
    },
    {
      code: `$ weft env set api DATABASE_URL --environment production < database-url.txt
$ weft env set worker DATABASE_URL --environment production < database-url.txt`,
      note: "REDIS_URL and SESSION_SECRET the same way, for production too",
    },
    {
      code: `$ weft deploy web
$ weft deploy api
$ weft deploy worker`,
      note: "With Weft's GitHub App on it, each push deploys all three",
    },
  ],
  /** What a branch's preview has of those variables; the commands are rendered as <code> in starter.astro. */
  previews: {
    own: "--environment preview",
    off: "weft projects update api --branch-previews off",
  },
  /** Identifiers for the deploy-ci line; rendered as <code> in starter.astro (never Markdown backticks). */
  deployCi: {
    workflow: ".github/workflows/deploy-weft.yml",
    token: "WEFT_TOKEN",
    apiUrl: "WEFT_API_URL",
  },
  gatesTitle: "What keeps it in shape",
  gates: [
    {
      title: "Seven packages",
      body: "domain, config, db, billing, webhooks, queue and ui. The apps reach Postgres, Valkey, Lago and Svix only through them.",
    },
    {
      title: "architecture.json",
      body: "What each app and package may use, checked by pnpm run arch:check.",
    },
    {
      title: "Nx module boundaries",
      body: "The same limits again as a lint rule, so an import across one is refused as it is written.",
    },
    {
      title: "Checks on every push",
      body: "Types, lint, tests and build, on your machine and in GitHub Actions.",
    },
  ],
  faqTitle: "Starter questions",
  faq: [
    {
      q: "What licence is the starter under?",
      a: "MIT: change it and ship it as you like. Weft Deploy remains open code under FSL-1.1-ALv2.",
    },
    {
      q: "Why is the worker different from the web and API apps?",
      a: "A BullMQ worker listens on no port. Set to run a worker alone, its project skips the wait for a port and the uptime checks a web process needs.",
    },
    {
      q: "What do Lago and Svix do here?",
      a: "Lago meters usage for billing, through packages/billing, and Svix delivers webhooks, through packages/webhooks. You bring both, and set their addresses and keys as variables. Without them the starter runs, with billing and webhooks off.",
    },
    {
      q: "Can coding agents deploy this?",
      a: "Yes. Give your agent https://mcp.weft.sh/v1/mcp and a Weft token: it can deploy a branch, read its logs and fix what failed.",
    },
  ],
  final: "Deploy three apps from one repository",
} as const;
