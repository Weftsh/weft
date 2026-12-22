// Micro-tools listed at /tools (WEF-62+). Page metadata lives here so content.ts stays under the line limit.
// Paths are literals (not imported from content.ts) so this module does not form an import cycle.

export const TOOL_PAGES = {
  tools: {
    path: "/tools",
    title: "Tools: calculators and agent APIs · Weft",
    description:
      "Keyless micro-tools for Weft: Vercel savings, vercel.json check, VPS sizing, domain readiness, Next.js Dockerfiles, and a Deployed with Weft badge.",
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
    id: "vercel-json-check",
    title: "vercel.json compatibility",
    body: "Paste a vercel.json: supported, mapped, warned, and unsupported keys, with a shareable grade.",
    href: "/tools/vercel-json-check",
    api: "POST /api/tools/vercel-json-check",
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
