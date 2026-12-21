// Micro-tools listed at /tools (WEF-62+). Kept beside content.ts so that file stays under the line limit.
// Paths are literals (not imported from content.ts) so this module does not form an import cycle.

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
] as const;
