// A team's private networks in words (decision 0167), the CLI's where it has them (`weft networks show`), so both say
// the same: what a network holds, what a preview with no partner of its own branch reaches, and, on a project's
// Access tab, which networks it is in.

import type { Network } from "@weft/sdk";

/** How a network's projects reach each other, whatever their names. */
const ADDRESS = "http://<project>.internal";

/** Names in a sentence: "a", "a and b", "a, b and c". */
function listed(names: readonly string[]): string {
  const last = names.at(-1) ?? "";
  return names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${last}` : last;
}

/** What `network` holds, and so who reaches whom. */
export function holds(network: Network): string {
  const { name, projects } = network;
  if (projects.length === 0) return `${name} holds no projects.`;
  if (projects.length === 1) return `${name} holds ${listed(projects)} alone: add another for it to reach.`;
  return `${name} holds ${listed(projects)}: each reaches the others at ${ADDRESS}.`;
}

/** What a preview with no partner of its own branch reaches. */
export function previews(reachProduction: boolean): string {
  return reachProduction
    ? "Previews reach the same branch's previews, and production where a project has none."
    : "Previews reach only the same branch's previews.";
}

export const NO_NETWORKS = `No networks yet: no project reaches another at ${ADDRESS}. Make one above.`;

/** The networks `project` is in, and who it reaches through them, for its Access tab. */
export function inNetworks(project: string, networks: readonly Network[]): string {
  const mine = networks.filter((network) => network.projects.includes(project));
  const others = (network: Network) => network.projects.filter((one) => one !== project);
  if (mine.length === 0) return `In no network: no other project reaches it at http://${project}.internal.`;
  const [only] = mine;
  if (mine.length === 1 && only) {
    const peers = others(only);
    if (peers.length === 0) return `In ${only.name}, alone: put another project in it for them to reach each other.`;
    const each = peers.length === 1 ? "they reach each other" : "each reaches the others";
    return `In ${only.name}, with ${listed(peers)}: ${each} at ${ADDRESS}.`;
  }
  const parts = mine.map((network) => {
    const peers = others(network);
    return peers.length ? `${network.name}, with ${listed(peers)}` : `${network.name}, alone`;
  });
  return `In ${parts.join("; in ")}: it reaches each of them, and they reach it, at ${ADDRESS}.`;
}
