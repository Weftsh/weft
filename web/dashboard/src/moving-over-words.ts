// What a row says of a deployment that some of production's servers have yet to build (decision 0036), apart from
// `moving-over.tsx` so a test can hold it, and from the words every row has (`app-words.ts`): few visits show it.

import type { Deployment, RunsOn } from "@weft/sdk";

import { serves } from "./app-words.ts";
import { list } from "./running-words.ts";
import { source } from "./source.ts";

type Behind = NonNullable<Deployment["moving_over"]>;

/** What visitors get until each of production's servers that is `behind` has the build of the deployment production
 * points at (decision 0036), named by its branch and commit, as its row is, for no row shows its id; and why a server's
 * last build failed. Servers that say the same are told of together. It is only those servers' visitors where another of
 * the `servers` production runs on serves the new one, or where the servers behind say different things. */
export function movingOver(
  behind: readonly Behind[],
  deployments: readonly Pick<Deployment, "id" | "branch" | "commit">[],
  servers: readonly RunsOn[] = [],
): string {
  const alike = new Map<string, Behind[]>();
  for (const over of behind) {
    const said = JSON.stringify([over.serves, over.failed]);
    alike.set(said, [...(alike.get(said) ?? []), over]);
  }
  const elsewhere = servers.some((on) => serves(on) && !behind.some((over) => over.server === on.server));
  const everyone = alike.size === 1 && !elsewhere;
  return [...alike.values()]
    .map((group) => stillOnTheOneBefore(group, deployments, everyone))
    .map((said, at, all) => (at < all.length - 1 && !said.endsWith(".") ? `${said}.` : said))
    .join(" ");
}

/** The words for servers that serve the same deployment meanwhile, and whose last build failed for the same reason. */
function stillOnTheOneBefore(
  group: readonly Behind[],
  deployments: readonly Pick<Deployment, "id" | "branch" | "commit">[],
  everyone: boolean,
): string {
  const names = group.map((over) => over.server);
  const { serves: id, failed } = group[0] ?? {};
  const row = deployments.find((d) => d.id === id);
  const before = row === undefined ? id : source(row);
  const visitors = everyone ? "visitors" : `${list(names.map((name) => `${name}'s`))} visitors`;
  const until = (end: string) => (before === undefined ? "" : ` Until ${end}, ${visitors} get ${before}.`);
  if (failed === undefined) return `Not built on ${list(names)} yet.${until("it is")}`;
  const [tries, can] = names.length === 1 ? ["tries", "it can"] : ["try", "they can"];
  return `${list(names)} could not build it, and ${tries} again.${until(can)} Why: ${failed}`;
}
