// Copy for /starter (Weft Nx monorepo starter). Kept beside content.ts so that file stays under the line limit.
// Facts match Weftsh/weft-starter#1. The starter is MIT; Weft Deploy itself stays open-code / FSL-1.1-ALv2.

export const STARTER_REPO = "https://github.com/Weftsh/weft-starter";

/** Page meta for /starter (kept here so content.ts stays under the line limit). */
export const STARTER_PAGE = {
  path: "/starter",
  title: "Nx monorepo starter for Weft · Weft",
  description:
    "Clone an MIT Nx monorepo with Vite React UI, Hono API and BullMQ worker. Architecture gates checked in CI, ready for Weft.",
} as const;

/** Listed under Docs → Guides (kept here so content.ts stays under the line limit). */
export const STARTER_DOCS = {
  name: "Nx monorepo starter",
  href: "/starter",
  body: "MIT-licensed Vite + React, Hono API and BullMQ worker workspace, with architecture gates and Weft project wiring.",
} as const;

export const STARTER = {
  eyebrow: "Nx monorepo starter",
  headline: "Web, API, and worker. Ready to deploy.",
  lead: "An MIT-licensed Nx workspace wired for Weft Deploy: Vite + React UI, a Hono API, and a BullMQ worker, with module boundaries that CI checks on every push.",
  cloneLabel: "Clone on GitHub",
  licenceNote:
    "The starter is MIT-licensed and ready to clone. Weft Deploy itself is open code (source-available under FSL-1.1-ALv2).",
  appsTitle: "Three deployable apps",
  appsLead: "Each app is its own deployable unit, with Dockerfiles and Weft project settings that match how it runs.",
  apps: [
    {
      id: "web",
      path: "apps/web",
      title: "Web",
      body: "Vite + React responsive UI. nginx Dockerfile listens on ports 80 and 8080.",
    },
    {
      id: "api",
      path: "apps/api",
      title: "API",
      body: "Hono HTTP API with /healthz, a session boundary, and Postgres + Valkey + Lago + Svix integration wiring.",
    },
    {
      id: "worker",
      path: "apps/worker",
      title: "Worker",
      body: "BullMQ background worker with no HTTP PORT. Runs in Weft worker_only mode.",
    },
  ],
  packagesTitle: "Seven bounded workspace packages",
  packagesLead: "Strict module boundaries keep domain rules, config, data and integrations in libraries apps import.",
  packages: ["domain", "config", "db", "billing", "webhooks", "queue", "ui"],
  gatesTitle: "Architecture and quality gates",
  gatesLead:
    "The same rules Weft holds itself to: declared boundaries, TypeScript strict, and CI that refuses a red build.",
  gates: [
    {
      title: "architecture.json",
      body: "Declared crate-style boundaries, checked with pnpm run arch:check.",
    },
    {
      title: "Nx module boundaries",
      body: "@nx/enforce-module-boundaries plus TypeScript strict across the workspace.",
    },
    {
      title: "Local and CI gates",
      body: "pnpm run typecheck, lint, test and build, with GitHub Actions CI on every push.",
    },
    {
      title: "Weft MCP for agents",
      body: ".cursor/mcp.json points at https://mcp.weft.sh/v1/mcp for AI coding agents.",
    },
  ],
  deployTitle: "Deploy all three with the CLI",
  deployLead:
    "weft/projects.json names each app's Dockerfile and marks the worker as worker_only, with the variables each one reads for you to fill in.",
  deploy: [
    {
      title: "weft/projects.json",
      body: "dockerfile_path per app, plus worker_only bootstrap commands for the BullMQ worker.",
    },
    {
      title: "Variables for services",
      body: "DATABASE_URL, REDIS_URL, LAGO_* and SVIX_* are yours to set, for services you run or rent: nothing on the Marketplace can be installed yet.",
    },
    {
      title: "Local stand-ins",
      body: "docker-compose.yml and .env.example for Postgres, Valkey and the rest on your laptop.",
    },
  ],
  /** Identifiers for the deploy-ci line; rendered as <code> in starter.astro (never Markdown backticks). */
  deployCi: {
    workflow: ".github/workflows/deploy-weft.yml",
    token: "WEFT_TOKEN",
    apiUrl: "WEFT_API_URL",
  },
  quickTitle: "Quick start",
  quickLead:
    "Fork the starter on GitHub, so your project deploys your own copy. Then clone it, check architecture, sign in and make one project per app, with your GitHub login in place of YOUR-LOGIN. Before you deploy the API and the worker, set the variables .env.example names on each, with weft env set.",
  /** After `weft env set`: a preview left on production's queue would take its jobs. */
  quickFlag: "--environment production",
  quickPreviews:
    "keeps them from branch previews, which would otherwise share production's database and queue. Give previews values of their own.",
  commands: [
    "git clone https://github.com/YOUR-LOGIN/weft-starter",
    "cd weft-starter",
    "pnpm install",
    "pnpm run arch:check",
    "weft login",
    "weft projects create weft-starter-web --repo YOUR-LOGIN/weft-starter --dockerfile apps/web/Dockerfile",
    "weft projects create weft-starter-api --repo YOUR-LOGIN/weft-starter --dockerfile apps/api/Dockerfile",
    "weft projects create weft-starter-worker --repo YOUR-LOGIN/weft-starter --dockerfile apps/worker/Dockerfile",
    "weft projects update weft-starter-worker --worker-only on",
    "weft deploy weft-starter-web",
    "weft deploy weft-starter-api",
    "weft deploy weft-starter-worker",
  ],
  relatedTitle: "Related",
  related: [
    { label: "Move from Vercel", href: "/move-from-vercel" },
    { label: "Docs", href: "/docs" },
    { label: "Pricing", href: "/pricing" },
  ],
  faqTitle: "Starter questions",
  faq: [
    {
      q: "What licence is the starter under?",
      a: "MIT. Clone it, change it, ship it. Weft Deploy remains open code under FSL-1.1-ALv2.",
    },
    {
      q: "Why is the worker different from the web and API apps?",
      a: "BullMQ workers do not listen on PORT. Weft's worker_only mode skips the port wait and uptime probes that a web process needs.",
    },
    {
      q: "What do Lago and Svix do here?",
      a: "Lago is the billing meter the packages/billing library talks to. Svix delivers webhooks from packages/webhooks. Run or rent both yourself, and set their variables on the API and the worker: neither can be installed from the Marketplace yet.",
    },
    {
      q: "Can coding agents deploy this?",
      a: "Yes. .cursor/mcp.json points at https://mcp.weft.sh/v1/mcp, so an agent with a Weft token can deploy, read logs and fix previews through Weft's MCP tools.",
    },
  ],
  final: "Clone the starter and deploy on Weft",
  finalNote: "MIT starter · Weft Deploy is open code (FSL-1.1-ALv2)",
} as const;
