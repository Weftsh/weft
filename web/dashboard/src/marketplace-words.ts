// A team's marketplace services in words (decision 0214): where one stands, what a link or an unlink did, and what
// installing, deleting or restoring one does, which is also what a browser agent is told needs a person.

import type {
  MarketplaceBackup,
  MarketplaceCatalogItem,
  MarketplaceRewired,
  MarketplaceService,
  Server,
} from "@weft/sdk";

import { ago } from "./when.ts";

const STANDING: Readonly<Record<string, string>> = {
  provisioning: "Starting",
  running: "Running",
  backing_up: "Running, and being backed up",
  restoring: "Being restored: what is linked to it may fail until that ends",
  failed: "Failed",
  stopped: "Stopped",
};

/** Names in a sentence: "a", "a and b", "a, b and c". */
function listed(names: readonly string[]): string {
  const last = names.at(-1) ?? "";
  return names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${last}` : last;
}

/** Where `service` stands, with what its server says of it: how far it is as it starts, or why it failed or stopped. While
 * that server is offline, that is how it was. */
export function standing(service: MarketplaceService, now = Date.now()): string {
  const { status, detail, server, server_silent_since: since } = service;
  const words = STANDING[status] ?? status;
  // A server says "starting" itself, with what holds it up, once it has the image.
  const further = status === "provisioning" ? detail?.replace(/^starting(: |$)/, "") : detail;
  const said = further ? `${words}: ${further}` : words;
  if (since === undefined) return said;
  return `${said.replace(/\.$/, "")}. Its server, ${server}, is offline: nothing is known of it since ${ago(since, now)}.`;
}

/** How long until the services are read again: while one starts, until it runs or has failed, and while one is backed up,
 * until that ends, and the service with it where that backup is its last. */
export function untilSettled(services: readonly MarketplaceService[] | undefined): number | undefined {
  const some = (is: string) => services?.some(({ status }) => status === is);
  if (some("provisioning")) return 3000;
  return some("backing_up") ? 5000 : undefined;
}

/** Whether `service` has never run, so that there is nothing to link, back up or restore. */
export function neverRan({ status, port }: MarketplaceService): boolean {
  return status === "provisioning" || (status === "failed" && port === null);
}

/** Whether something answers for `service`, so that a project may be linked to it. */
export function answers({ status }: MarketplaceService): boolean {
  return status === "running" || status === "backing_up" || status === "restoring";
}

/** What an app of the catalog takes, before it is installed. */
export function takes({ memory_mb: memory }: MarketplaceCatalogItem): string {
  return memory === undefined
    ? "Runs on your own server."
    : `Runs on your own server and takes ${memory} MB of its memory.`;
}

/** What installing `app` does. */
export function installing({ name, memory_mb: memory }: MarketplaceCatalogItem): string {
  const of = memory === undefined ? "" : ` and takes ${memory} MB of its memory`;
  return `${name} starts on one of the team's servers${of} until it is deleted.`;
}

/** What losing the server of a service means, before anything is kept in it. */
export const ON_ONE_SERVER =
  "If its server is lost, only its backups remain: it has none until you make or schedule one.";

/** Whether a service can be put on `server`, if it has the memory: that it has not is the API's to say. */
export function runsServices({ status, runs_services: runs }: Server): boolean {
  return status === "online" && runs === true;
}

/** `server` as a choice of one. */
export function serverWords({ id, address }: Server): string {
  return address ? `${id} (${address})` : id;
}

/** Where the backups of `service` go now; or, once the team has another bucket than the one they went to, that none do. */
export function backedUpTo(service: MarketplaceService): string {
  const { has_backup_config: kept, backup_bucket: bucket, own_bucket: teams, bucket_changed: changed } = service;
  if (!kept) return "Nothing is backed up yet";
  if (changed) return `Nothing is backed up: ${bucket} is not the team's bucket any more. Choose a bucket again.`;
  if (teams) return `The team's bucket, ${bucket}`;
  return bucket ? `${bucket}, a bucket you chose` : "A bucket you chose";
}

/** When `service` is backed up. */
export function backedUpWhen({ backup_schedule: schedule }: MarketplaceService): string {
  return schedule ? `On the schedule ${schedule}, and when asked` : "Only when asked: it has no schedule";
}

/** What a link or an unlink changed, and what is deployed again to take it, then a line for each that is not, with why. */
export function afterRewiring(did: MarketplaceRewired, verb: "Linked" | "Unlinked"): string {
  const where = verb === "Linked" ? "set in" : "taken out of";
  const variables = did.environments.length
    ? `its variables ${where} ${listed(did.environments)}`
    : "no variable changed";
  const again = (did.redeploys ?? []).map((redeploy) =>
    redeploy.environment === "production" ? "production" : `the preview of ${redeploy.branch}`,
  );
  const deploying = again.length ? ` Deploying ${listed(again)} again with the change.` : "";
  return [`${verb} ${did.project}: ${variables}.${deploying}`, ...(did.kept ?? [])].join("\n");
}

/** What unlinking `project` does to it. */
export function unlinking(service: MarketplaceService, project: string): string {
  return `${project} loses the variables ${service.name} set in it, and is deployed again without them.`;
}

/** What deleting `service` does, takes with it and leaves. `without` is what is lost where no last backup is taken.
 * Each is a line of its own. */
export function deleting(service: MarketplaceService, without?: string): string {
  const { name, projects, template } = service;
  const [loses, is] = projects.length === 1 ? ["loses", "is"] : ["lose", "are"];
  const apps = projects.length
    ? [`${listed(projects)} ${loses} the variables ${name} set, and ${is} deployed again without them.`]
    : [];
  if (neverRan(service)) return [`${name} never ran, so there is nothing to back up.`, ...apps].join("\n");
  if (without !== undefined) return [without, ...apps].join("\n");
  return [
    `${name} is backed up one last time to its bucket, and deleted with everything it holds only once that backup is complete. ` +
      "If the backup fails, nothing is deleted. What apps write while it is made may not be in it.",
    ...apps,
    `Its completed backups stay, for another ${template} service to be restored from.`,
  ].join("\n");
}

/** What restoring `backup` into `service` does to what it holds. */
export function restoring(service: MarketplaceService, backup: MarketplaceBackup): string {
  const what = backup.service_name === service.name ? "" : ` of ${backup.service_name}`;
  return `Everything ${service.name} holds now is replaced by backup ${backup.id}${what}. What is linked to it may fail until that ends.`;
}
