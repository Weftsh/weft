// Micro-tools listed at /tools (WEF-62+). Page metadata lives here so content.ts stays under the line limit.
// Paths are literals (not imported from content.ts) so this module does not form an import cycle.

export const TOOL_PAGES = {
  tools: {
    path: "/tools",
    title: "Tools: calculators and agent APIs · Weft",
    description:
      "Micro-tools for Weft: Vercel and PaaS savings, compose and env helpers, cron builders, VPS sizing, domains, Dockerfiles, and a Deployed with Weft badge.",
  },
  vercelCalculator: {
    path: "/tools/vercel-calculator",
    title: "Vercel bill → Weft savings calculator · Weft",
    description:
      "Compare Vercel Pro seats and overages to Weft at $5/mo plus DigitalOcean droplets at cost. Share a PNG receipt.",
  },
  vercelJsonCheck: {
    path: "/tools/vercel-json-check",
    title: "vercel.json compatibility checker · Weft",
    description:
      "Paste a vercel.json and see which keys Weft supports, maps, warns on, or still ignores, as a deploy reads it.",
  },
  vpsSize: {
    path: "/tools/vps-size",
    title: "VPS sizing calculator · Weft",
    description:
      "Pick a DigitalOcean droplet for your apps and traffic, with Weft hosted cost and a shareable stack card.",
  },
  domainCheck: {
    path: "/tools/domain-check",
    title: "Custom domain / SSL / CAA readiness · Weft",
    description:
      "See the DNS and CAA records a custom domain needs for HTTPS on Weft. It only gives advice, and never connects to your host.",
  },
  nextjsDockerfile: {
    path: "/tools/nextjs-dockerfile",
    title: "Next.js standalone Dockerfile · Weft",
    description:
      "Generate a multi-stage Next.js standalone Dockerfile that listens on Weft's PORT, plus a next.config snippet.",
  },
  badge: {
    path: "/tools/badge",
    title: "Deployed with Weft badge · Weft",
    description: "Copy Markdown or HTML for a Deployed with Weft README or footer badge that links to weft.sh.",
  },
  paasBillCalculator: {
    path: "/tools/paas-bill-calculator",
    title: "Railway, Render and Heroku against your own server · Weft",
    description:
      "What your apps cost a month on Railway, Render and Heroku, at the prices they publish, beside Weft on a server of your own, databases included.",
  },
  composeToWeft: {
    path: "/tools/compose-to-weft",
    title: "What your compose file becomes · Weft",
    description:
      "Paste a docker-compose.yml: the project each app in it becomes on Weft, the Dockerfile lines and commands that make them, and what stays behind.",
  },
  envLinter: {
    path: "/tools/env-linter",
    title: "Check a .env file, then set it on Weft · Weft",
    description:
      "Paste a .env: placeholders, short secrets, addresses only your laptop knows, and the commands that set the rest. Nothing leaves the page.",
  },
  cronHealthcheck: {
    path: "/tools/cron-healthcheck",
    title: "See when a cron will run · Weft",
    description:
      "Read a five-field cron schedule back in words, with its next five runs, then take the platform.json that has Weft keep it, or a check for your app.",
  },
} as const;

export const TOOLS = [
  {
    id: "vercel-calculator",
    title: "Vercel bill → Weft",
    body: "Compare Vercel Pro to Weft on DigitalOcean. Live estimate, shareable URL, PNG receipt.",
    href: "/tools/vercel-calculator",
    api: "POST /api/tools/vercel-savings",
  },
  {
    id: "paas-bill-calculator",
    title: "Railway, Render or Heroku against your own server",
    body: "A month of your apps on each, at the prices they publish, beside Weft on a server you rent, databases included.",
    href: "/tools/paas-bill-calculator",
    api: null,
  },
  {
    id: "vercel-json-check",
    title: "vercel.json compatibility",
    body: "Paste a vercel.json: supported, mapped, warned, and unsupported keys, with a shareable grade.",
    href: "/tools/vercel-json-check",
    api: "POST /api/tools/vercel-json-check",
  },
  {
    id: "compose-to-weft",
    title: "Compose file to projects",
    body: "Paste a docker-compose.yml: a project for each app in it, the commands that make them, and what stays behind.",
    href: "/tools/compose-to-weft",
    api: null,
  },
  {
    id: "env-linter",
    title: "Check a .env file",
    body: "Placeholders, short secrets, addresses only your laptop knows, then the commands that set the rest on Weft.",
    href: "/tools/env-linter",
    api: null,
  },
  {
    id: "cron-healthcheck",
    title: "Read a cron schedule",
    body: "Five fields in words, with the next five runs, the platform.json that keeps them, and a check for your app.",
    href: "/tools/cron-healthcheck",
    api: null,
  },
  {
    id: "vps-size",
    title: "VPS sizing",
    body: "Framework, apps, traffic and DB → recommended DigitalOcean droplet, Weft monthly cost, shareable stack card.",
    href: "/tools/vps-size",
    api: "POST /api/tools/vps-size",
  },
  {
    id: "domain-check",
    title: "Domain / SSL / CAA",
    body: "The DNS and CAA records a custom domain needs for Weft HTTPS. Advice only: it never connects to your host.",
    href: "/tools/domain-check",
    api: "POST /api/tools/domain-check",
  },
  {
    id: "nextjs-dockerfile",
    title: "Next.js Dockerfile",
    body: "Generate a standalone Next.js Dockerfile that Weft can run as an image app, with next.config snippet.",
    href: "/tools/nextjs-dockerfile",
    api: "POST /api/tools/nextjs-dockerfile",
  },
  {
    id: "badge",
    title: "Deployed with Weft badge",
    body: "Copy Markdown or HTML for a README/footer badge that links to weft.sh.",
    href: "/tools/badge",
    api: "GET /badge.svg",
  },
] as const;
