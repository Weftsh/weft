// What an activity entry says, as a sentence a person reads at a glance ("octocat rolled site back"), rather than
// the operation and path the log keeps ("projects.rollback" and the project's rollback route). The names in the path
// are matched against the operation's route in the contract, so every write the API offers has its words; a test
// holds that, and the reads that hand out a secret have theirs too. Entries the autoscaler writes are sentences
// already and pass through.

// `ROUTES`, not `OPERATIONS`: the log needs each route, not each summary. And `OPERATOR_ROUTES` and `TOKEN_ROUTES`,
// read only here: what the operator's token did, and what a token did that no session may, are logged too, though no
// page ever sends either.
import { decoded, type OperationId, OPERATOR_ROUTES, type Route, ROUTES, TOKEN_ROUTES } from "@weft/sdk";

type Named = Readonly<Record<string, string>>;

const SAYS: Partial<Record<OperationId, (p: Named) => string>> = {
  "access.allow": (p) => `let someone into ${p.name}'s previews`,
  "access.deny": (p) => `took someone out of ${p.name}'s previews`,
  "access.protect_production": (p) => `changed whether ${p.name}'s production asks for sign-in`,
  "access.private": (p) => `changed whether ${p.name} is private`,
  "networks.create": () => "made a private network",
  "networks.delete": (p) => `deleted the network ${p.network}`,
  "networks.add": (p) => `put a project in the network ${p.network}`,
  "networks.remove": (p) => `took ${p.project} out of the network ${p.network}`,
  "networks.previews_reach_production": (p) => `changed what previews in the network ${p.network} reach`,
  "marketplace.provision": () => "provisioned a marketplace service",
  "marketplace.delete": (p) => `deleted the marketplace service ${p.service}`,
  "marketplace.link": (p) => `linked ${p.project} to the marketplace service ${p.service}`,
  "marketplace.unlink": (p) => `unlinked ${p.project} from the marketplace service ${p.service}`,
  "marketplace.backup_config": (p) => `changed where ${p.service} is backed up`,
  "marketplace.backup": (p) => `asked for a backup of ${p.service}`,
  "marketplace.restore": (p) => `asked for ${p.service} to be restored from a backup`,
  "share.create": (p) => `made a share link for ${p.name}`,
  "share_links.revoke": (p) => `revoked a share link of ${p.name}`,
  "firewall.block": (p) => `blocked addresses from ${p.name}`,
  "firewall.allow": (p) => `let addresses into ${p.name}`,
  "firewall.remove": (p) => `took a firewall rule away from ${p.name}`,
  "firewall.limit": (p) => `changed ${p.name}'s rate limit`,
  "firewall.cloudflare": (p) => `changed whether Cloudflare is in front of ${p.name}`,
  "jobs.enqueue": (p) => `queued a background job for ${p.name}`,
  "app_key.rotate": (p) => `rotated ${p.name}'s production key`,
  "runs.create": (p) => `ran a command against ${p.name}`,
  "blobs.upload": (p) => `signed an upload to ${p.name}'s blobs`,
  "blobs.delete": (p) => `removed a file from ${p.name}'s blobs`,
  "uploads.create": (p) => `started uploading a folder to deploy ${p.name}`,
  "clouds.connect": () => "connected a cloud account",
  "clouds.disconnect": (p) => `disconnected ${p.provider}`,
  "clouds.scaling": (p) => `changed autoscaling in ${p.provider}`,
  "clouds.limit": (p) => `changed the server limit in ${p.provider}`,
  "clouds.size": (p) => `changed the server size in ${p.provider}`,
  "clouds.sizes_for_token": () => "looked up the server sizes a cloud provider offers",
  "edge.enable": () => "turned edge mode on",
  "edge.disable": () => "turned edge mode off",
  "billing.checkout": () => "opened a checkout for the plan",
  "billing.portal": () => "opened Stripe's billing portal",
  "referrals.copied": () => "copied the team's referral link",
  "storage.connect": () => "connected the team's bucket",
  "storage.disconnect": () => "disconnected the team's bucket",
  "servers.label": (p) => `changed what ${p.id} takes`,
  "servers.weft_logs": (p) => `changed whether ${p.id} sends Weft's own log lines`,
  "servers.create": (p) => `made a server in ${p.provider}`,
  "servers.destroy": (p) => `destroyed ${p.id}`,
  "projects.create": () => "made a project",
  "import.vercel": () => "imported a project from Vercel",
  "projects.update": (p) => `changed ${p.name}'s settings`,
  "projects.delete": (p) => `deleted the project ${p.name}`,
  "projects.stop": (p) => `stopped ${p.name}`,
  "projects.start": (p) => `started ${p.name}`,
  "deployments.create": (p) => `deployed ${p.name}`,
  "deployments.promote": (p) => `promoted a deployment of ${p.name}`,
  "projects.rollback": (p) => `rolled ${p.name} back`,
  "previews.remove": (p) => `removed a preview of ${p.name}`,
  "env.set": (p) => `set ${p.key} on ${p.name}`,
  "env.unset": (p) => `removed ${p.key} from ${p.name}`,
  "env.pull": (p) => `read ${p.name}'s ${p.environment} variables`,
  "env.copy_from": (p) => `copied variables into ${p.name}`,
  "env.export": (p) => `exported ${p.name}'s encrypted .env`,
  "domains.add": (p) => `added a domain to ${p.name}`,
  "domains.remove": (p) => `removed ${p.domain} from ${p.name}`,
  "bypass.create": (p) => `made a bypass token for ${p.name}`,
  "bypass.revoke": (p) => `revoked a bypass token of ${p.name}`,
  "members.add": () => "added a member",
  "members.remove": (p) => `removed ${p.login} from the team`,
  "servers.connect": () => "connected a server",
  "servers.install": (p) => `installed Weft on ${p.id}`,
  "servers.install_script": (p) => `read ${p.id}'s install script`,
  "servers.remove": (p) => `removed ${p.id}`,
  "servers.drain": (p) => `drained ${p.id}`,
  "servers.undrain": (p) => `stopped draining ${p.id}`,
  "servers.rotate_key": (p) => `rotated ${p.id}'s SSH key`,
  "servers.revoke_key": (p) => `revoked ${p.id}'s SSH key`,
  "tokens.create": () => "made a token",
  "tokens.revoke": (p) => `revoked ${p.id}`,
  "alerts.add": () => "named an address for the team's alerts",
  "alerts.remove": (p) => `stopped mailing alerts to ${p.address}`,
  "alerts.settings.update": () => "changed the team's uptime mail defaults",
  "webhooks.create": () => "named an endpoint for the team's events",
  "webhooks.update": (p) => `changed the webhook ${p.id}`,
  "webhooks.delete": (p) => `removed the webhook ${p.id}`,
  "webhooks.rotate": (p) => `rotated the signing secret of ${p.id}`,
  "webhooks.test": (p) => `queued a test delivery to ${p.id}`,
  "agents.halt": () => "halted the agent rollout",
  "abuse.takedown": (p) => `took ${p.project} down`,
  "abuse.restore": (p) => `put ${p.project} back`,
  "abuse.dismiss": () => "dismissed a report of abuse",
};

/** The names a path gives its route's placeholders: `…/projects/{name}` and `…/projects/site` give `name: site`. */
export function named(route: string, path: string): Named | undefined {
  const want = route.split("/");
  const got = (path.split("?")[0] ?? "").split("/");
  if (want.length !== got.length) return undefined;
  const found: Record<string, string> = {};
  for (const [i, part] of want.entries()) {
    const value = got[i] ?? "";
    const placeholder = /^\{(\w+)\}$/.exec(part)?.[1];
    if (placeholder) found[placeholder] = decoded(value);
    else if (part !== value) return undefined;
  }
  return found;
}

const EVERY_ROUTE: { readonly [Id in OperationId]: Route } = {
  ...ROUTES,
  ...OPERATOR_ROUTES,
  ...TOKEN_ROUTES,
};

function isOperation(id: string): id is OperationId {
  return Object.hasOwn(EVERY_ROUTE, id);
}

/** Whether the entry is a request the API refused, which the log writes with why, once a minute (decision 0190). */
export function refused(what: string): boolean {
  return what.endsWith(" (refused)");
}

/**
 * The entry's `what` as a sentence's predicate: "rolled site back", what was done or, for an entry not done, asked
 * for (a dry run, or a request refused). A delete that waits for a last backup has deleted nothing, and says so.
 * Anything it cannot read passes through.
 */
export function said(what: string): string {
  const [id = "", path = ""] = what.split(" ");
  if (!isOperation(id)) return what;
  const say = SAYS[id];
  const [, route = ""] = EVERY_ROUTE[id].split(" ");
  const names = named(route, path);
  if (names && what.endsWith(", not deleted yet)")) {
    const { service } = names;
    return what.includes("(began ")
      ? `began the last backup of ${service}, which is deleted once that is complete`
      : `asked for ${service} to be deleted, whose last backup is under way`;
  }
  return say && names ? say(names) : what;
}

export interface Run<T> {
  readonly entry: T;
  /** How many entries in a row said the same thing, by the same hand. */
  readonly times: number;
}

/** Entries in a row that say the same, by the same hand, as one: "deployed site (4 times)". */
export function runs<T extends { by: string; what: string; why: string; done: boolean }>(
  entries: readonly T[],
): Run<T>[] {
  const out: Run<T>[] = [];
  for (const entry of entries) {
    const last = out.at(-1);
    const same =
      last &&
      last.entry.by === entry.by &&
      last.entry.what === entry.what &&
      last.entry.why === entry.why &&
      last.entry.done === entry.done;
    if (same) out[out.length - 1] = { entry: last.entry, times: last.times + 1 };
    else out.push({ entry, times: 1 });
  }
  return out;
}

/** The operations that change something, which the log records: each must have its words (a test holds it). */
export function unsaid(): string[] {
  return (Object.keys(EVERY_ROUTE) as OperationId[]).filter((id) => !EVERY_ROUTE[id].startsWith("GET ") && !SAYS[id]);
}
