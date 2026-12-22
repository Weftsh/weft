// What a deployment runs, each thing in full (decision 0080), in the words `weft deployments list` prints: commands,
// paths and schedules as code. Loaded with the list, once someone opens it.

import type { Running, Site, Toolchain } from "@weft/sdk";

import { framework, list } from "./running-words.ts";

/** The most functions, or job paths, named one by one; past it, how many more there are. */
const FUNCTIONS_NAMED = 5;

/** What serves its pages, in full, with the command or file it comes from. */
function siteLine(site: Site): string {
  const name = framework(site);
  switch (site.kind) {
    case "files":
      return site.directory
        ? `The router, serving the files in \`${site.directory}\``
        : "The router, serving the build's files";
    case "server":
      return name ? `${name}'s server, \`${site.command}\`` : `A web process, \`${site.command}\``;
    case "image":
      return `The image \`${site.dockerfile}\` builds`;
    case "output":
      return "A build output's routes, files and functions";
  }
}

/** The same for a deployment that answers no visitors: it runs only workers or crons (decision 0206). */
function noSiteLine(site: Site): string {
  return site.kind === "image" ? `${siteLine(site)}, which answers no visitors` : "Nothing that answers visitors";
}

/** The package managers as a person writes them, as `weft deployments list` says them. */
const MANAGERS = { pnpm: "pnpm", yarn: "Yarn", "yarn-berry": "Yarn", bun: "Bun" } as const;

/** The Node and package manager it runs on, and Bun when its app runs on it: "On Node 22.11.0 with pnpm 9.15.0". */
function toolchainLine({ node, manager, bun }: Toolchain): string {
  const tools = `On Node ${node} with ${manager ? `${MANAGERS[manager.tool]} ${manager.version}` : "npm"}`;
  return bun ? `${tools} and Bun ${bun}` : tools;
}

/** The paths the app's background jobs are sent to, five at most by name: "Background jobs to `/api/email`". */
export function jobsLine(paths: readonly string[]): string {
  const distinct = [...new Set(paths)];
  const named = distinct.slice(0, FUNCTIONS_NAMED).map((path) => `\`${path}\``);
  if (distinct.length > FUNCTIONS_NAMED) named.push(`${distinct.length - FUNCTIONS_NAMED} more`);
  return `Background jobs the app queues, to ${list(named)}`;
}

/** Each thing it runs, one line each, commands and paths as code. */
export function runningLines(running: Running): string[] {
  const functions = running.functions ?? [];
  const lines = [running.no_site ? noSiteLine(running.site) : siteLine(running.site)];
  if (running.toolchain) lines.push(toolchainLine(running.toolchain));
  lines.push(...functions.slice(0, FUNCTIONS_NAMED).map((f) => `The function \`${f}\``));
  if (functions.length > FUNCTIONS_NAMED) lines.push(`${functions.length - FUNCTIONS_NAMED} more functions`);
  lines.push(...(running.workers ?? []).map((w) => `The worker ${w.name}, \`${w.command}\``));
  // A schedule reads as one thing: it never breaks across lines on a phone.
  const schedule = (cron: { schedule: string }) => cron.schedule.replaceAll(" ", " ");
  lines.push(
    ...(running.crons ?? []).map((c) =>
      c.command === undefined
        ? `A cron job calling \`${c.path}\` at \`${schedule(c)}\``
        : `A cron job running \`${c.command}\` at \`${schedule(c)}\``,
    ),
  );
  return lines;
}
