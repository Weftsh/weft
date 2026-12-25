// What destroying a server costs the team, for the confirmation dialog: which apps it hosts and which of those have
// nowhere else to go, whether the cloud VM and edge address go with it, and how the account's server count changes.
// Built from `servers.list`, `clouds.list` and `edge.show` so the dialog names the same facts the row already shows.

import type { Cloud, Edge, Server, States } from "@weft/sdk";

import { inStates } from "./server-apps-words.ts";

/** One app placed on the server about to go, and whether another of the team's servers also hosts it. */
export interface HostedApp {
  readonly name: string;
  /** No other server in the team hosts it: destroying this one takes it offline. */
  readonly sole: boolean;
}

/** Apps on `server`, each marked sole when no other non-removed peer lists the same name. */
export function hostedApps(server: Server, peers: readonly Server[]): readonly HostedApp[] {
  const apps = server.apps ?? [];
  return apps.map((name) => ({
    name,
    sole: !peers.some((peer) => peer.id !== server.id && peer.status !== "removed" && (peer.apps ?? []).includes(name)),
  }));
}

/** "1 running, 2 frozen", or nothing when the server has not said. */
export function hostedStates(states: States | undefined): string {
  return states ? inStates(states) : "";
}

/** How many of the team's servers will remain in this cloud account after `id` is destroyed. */
export function serversLeft(cloud: Cloud | undefined, id: string): { readonly before: number; readonly after: number } {
  const before = cloud?.servers.length ?? 1;
  const after = cloud ? cloud.servers.filter((server) => server !== id).length : Math.max(0, before - 1);
  return { before, after };
}

/** Whether this server holds or stands by for the team's edge address. */
export function edgeRole(
  edge: Edge | undefined,
  id: string,
): { readonly role: "holder" | "standby" | "none"; readonly address?: string } {
  if (!edge || edge.ending !== undefined) return { role: "none" };
  if (edge.holder === id) return { role: "holder", address: edge.address };
  if (edge.standby === id) return { role: "standby", address: edge.address };
  return { role: "none" };
}

/** The cloud VM / disk / edge lines for a server Weft made. */
export function destroyInfra(cloud: string, edge: ReturnType<typeof edgeRole>): readonly string[] {
  const lines = [
    `${cloud} permanently deletes the cloud VM (droplet or equivalent) and everything on its disk. Local builds, logs and frozen snapshots on that disk are gone.`,
  ];
  if (edge.role === "holder" && edge.address) {
    lines.push(
      `This server holds the team's edge address ${edge.address}: destroy is refused until edge mode is turned off or another server holds it.`,
    );
  } else if (edge.role === "standby" && edge.address) {
    lines.push(
      `This server is the standby for the team's edge address ${edge.address}: after it is gone, failover has no standby until another server joins.`,
    );
  } else {
    lines.push("It does not hold the team's edge address.");
  }
  return lines;
}

/** How the cloud account's server count and monthly ceiling change. */
export function destroyBilling(cloud: Cloud | undefined, id: string): string {
  const { before, after } = serversLeft(cloud, id);
  if (!cloud) {
    return `Your team's active server count goes from ${before} to ${after}.`;
  }
  const most = cloud.most_a_month ? ` At most ${cloud.most_a_month} at the current limit.` : "";
  if (cloud.price_cents !== undefined && cloud.currency) {
    return `${cloud.provider} goes from ${before} to ${after} servers Weft made.${most}`;
  }
  return `${cloud.provider} goes from ${before} to ${after} servers Weft made.${most}`;
}

/** Short consequence for `data-agent-confirm` and the closing sentence of the dialog. */
export function destroyConsequence(cloud: string): string {
  return `${cloud} deletes the server and everything on its disk. Weft refuses while an app is still placed there. This cannot be undone.`;
}

/** Apps that have no other server: destroying this one takes them offline. */
export function soleApps(apps: readonly HostedApp[]): readonly string[] {
  return apps.filter((app) => app.sole).map((app) => app.name);
}
