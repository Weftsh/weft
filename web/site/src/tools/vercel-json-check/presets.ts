// Realistic sample vercel.json documents for the web widget.

export interface Preset {
  id: string;
  label: string;
  /** Document shown in the editor; values are illustrative only. */
  document: Record<string, unknown>;
}

export const PRESETS: Preset[] = [
  {
    id: "next-rewrites-headers",
    label: "Next.js rewrites + headers",
    document: {
      rewrites: [{ source: "/blog/:slug", destination: "/news/:slug" }],
      headers: [
        {
          source: "/(.*)",
          headers: [
            { key: "X-Frame-Options", value: "DENY" },
            { key: "X-Content-Type-Options", value: "nosniff" },
          ],
        },
      ],
      cleanUrls: true,
    },
  },
  {
    id: "redirects-crons",
    label: "Redirects + crons",
    document: {
      redirects: [
        { source: "/old", destination: "/new", permanent: true },
        { source: "/tmp", destination: "/t", statusCode: 302 },
      ],
      crons: [{ path: "/api/cleanup", schedule: "0 5 * * *" }],
      functions: { "api/*.js": { maxDuration: 30 } },
    },
  },
  {
    id: "unsupported-edge-kv",
    label: "Unsupported Edge / KV",
    document: {
      rewrites: [{ source: "/(.*)", destination: "/index.html" }],
      regions: ["iad1"],
      functions: {
        "api/edge.ts": { runtime: "edge", memory: 1024, maxDuration: 10 },
      },
      kv: { store: "sessions" },
      edge: { regions: ["iad1"] },
    },
  },
];

export function presetById(id: string): Preset | undefined {
  return PRESETS.find((p) => p.id === id);
}
