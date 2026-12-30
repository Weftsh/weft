// A team's marketplace services in words (decision 0214): where one stands, what a link or an unlink did, and what
// deleting one or restoring it takes with it, which is also what a browser agent is told needs a person.

import type { MarketplaceBackup, MarketplaceRewired, MarketplaceService } from "@weft/sdk";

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

/** Where `service` stands, with why when it failed. */
export function standing(service: MarketplaceService): string {
  const words = STANDING[service.status] ?? service.status;
  return service.detail ? `${words}: ${service.detail}` : words;
}

/** Where the backups of `service` go now; or, once the team has another bucket than the one they went to, that none do. */
export function backedUpTo(service: MarketplaceService): string {
  const { has_backup_config: kept, backup_bucket: bucket, own_bucket: teams, bucket_changed: changed } = service;
  if (!kept) return "None chosen, so nothing is backed up";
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

/** What deleting `service` takes with it, and what it leaves. */
export function deleting(service: MarketplaceService): string {
  const { name, projects, template } = service;
  const apps = projects.length
    ? ` ${listed(projects)} ${projects.length === 1 ? "loses the variables" : "lose the variables"} it set, and ${
        projects.length === 1 ? "is" : "are"
      } deployed again without them.`
    : "";
  const backups = `Its completed backups stay, for another ${template} service to be restored from.`;
  return `Everything ${name} holds goes with it.${apps} ${backups}`;
}

/** What restoring `backup` into `service` does to what it holds. */
export function restoring(service: MarketplaceService, backup: MarketplaceBackup): string {
  const what = backup.service_name === service.name ? "" : ` of ${backup.service_name}`;
  return `Everything ${service.name} holds now is replaced by backup ${backup.id}${what}. What is linked to it may fail until that ends.`;
}
