// What a deployment runs, at a glance (decision 0080): what serves its site, and how many functions, workers and cron
// jobs run beside it. Each thing in full is `running-lines.ts`, loaded once someone opens the list.

import type { Running, Site } from "@weft/sdk";

/** A framework's name as its makers write it, by the id `vercel.json` uses; none for a plain Node server. */
const FRAMEWORKS: Readonly<Record<string, string>> = {
  nextjs: "Next.js",
  nuxtjs: "Nuxt",
  remix: "Remix",
  "react-router": "React Router",
  sveltekit: "SvelteKit",
  "sveltekit-1": "SvelteKit",
  astro: "Astro",
  gatsby: "Gatsby",
  vite: "Vite",
  "create-react-app": "Create React App",
};

export function framework(site: Site): string | undefined {
  return site.kind === "server" && site.framework ? FRAMEWORKS[site.framework] : undefined;
}

/** What runs its pages, in a few words, for a site that is more than files: "Next.js's server", "a web process". */
function processShort(site: Exclude<Site, { kind: "files" }>): string {
  const name = framework(site);
  switch (site.kind) {
    case "server":
      return name ? `${name}'s server` : "a web process";
    case "image":
      return "a Dockerfile's image";
    case "output":
      return "a build output";
  }
}

function count(n: number, one: string, many: string): string | undefined {
  if (n === 0) return undefined;
  return `${n} ${n === 1 ? one : many}`;
}

/** Joined as a person says a list: "a, b and c". */
export function list(parts: readonly string[]): string {
  if (parts.length < 2) return parts.join("");
  return `${parts.slice(0, -1).join(", ")} and ${parts.at(-1)}`;
}

/** At a glance: "Runs Next.js's server, 1 worker and 1 cron job", with "background jobs" when the app has queued any;
 * "Serves static files" when the router alone answers. */
export function runningSummary(running: Running, queues = false): string {
  const counts = [
    count(running.functions?.length ?? 0, "function", "functions"),
    count(running.workers?.length ?? 0, "worker", "workers"),
    count(running.crons?.length ?? 0, "cron job", "cron jobs"),
    queues ? "background jobs" : undefined,
  ].filter((part): part is string => part !== undefined);
  const site = running.site;
  // It runs only workers or crons (decision 0206): an image is still named, as what runs them.
  if (running.no_site && site.kind !== "image") return counts.length ? `Runs ${list(counts)}` : "Answers no visitors";
  if (site.kind === "files") return counts.length ? `Serves static files, with ${list(counts)}` : "Serves static files";
  const runs = `Runs ${list([processShort(site), ...counts])}`;
  return running.no_site ? `${runs}, answering no visitors` : runs;
}
