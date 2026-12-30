import assert from "node:assert/strict";
import { test } from "node:test";

import type { MarketplaceBackup, MarketplaceCatalogItem, MarketplaceService, Server } from "@weft/sdk";

import {
  afterRewiring,
  backedUpTo,
  backedUpWhen,
  deleting,
  restoring,
  runsServices,
  standing,
  takes,
  unlinking,
  untilStarted,
} from "./marketplace-words.ts";

const service = (more: Partial<MarketplaceService> = {}): MarketplaceService => ({
  id: "svc_1",
  name: "shop-db",
  template: "neon",
  status: "running",
  server: null,
  port: null,
  projects: ["shop"],
  has_backup_config: true,
  detail: null,
  ...more,
});

const backup = (serviceName: string): MarketplaceBackup => ({
  id: "bak_1",
  service: "svc_1",
  service_name: serviceName,
  bucket: "backups",
  object_key: "bak_1.dump",
  status: "complete",
  bytes: 9,
  created_at: 0,
  finished_at: 1,
  detail: null,
});

test("says where a service stands, and why when it failed", () => {
  assert.equal(standing(service()), "Running");
  assert.equal(standing(service({ status: "failed", detail: "no such object" })), "Failed: no such object");
  assert.equal(standing(service({ status: "stopped", detail: "its disk is full" })), "Stopped: its disk is full");
  const starting = (detail: string) => standing(service({ status: "provisioning", detail }));
  assert.equal(starting("fetching its image"), "Starting: fetching its image");
  assert.equal(starting("starting"), "Starting");
  assert.equal(starting("starting: its disk is full"), "Starting: its disk is full");
});

test("says of a service whose server is offline how it was, and since when nothing is known", () => {
  const offline = { server: "srv_1", server_silent_since: 0 };
  const since = "Its server, srv_1, is offline: nothing is known of it since 5 minutes ago.";
  assert.equal(standing(service(offline), 300_000), `Running. ${since}`);
  const failed = service({ ...offline, status: "failed", detail: "no such object." });
  assert.equal(standing(failed, 300_000), `Failed: no such object. ${since}`);
});

test("reads the services again while one starts, and not once each runs or has failed", () => {
  assert.equal(untilStarted([service(), service({ status: "provisioning" })]), 3000);
  assert.equal(untilStarted([service(), service({ status: "failed" })]), undefined);
  assert.equal(untilStarted(undefined), undefined);
});

test("says what an app takes, and offers it the servers that are online and run services", () => {
  const app = { memory_mb: 512 } as MarketplaceCatalogItem;
  assert.equal(takes(app), "Runs on your own server and takes 512 MB of its memory.");
  assert.equal(takes({} as MarketplaceCatalogItem), "Runs on your own server.");
  const server = (status: string, runs?: boolean) => ({ status, runs_services: runs }) as Server;
  assert.equal(runsServices(server("online", true)), true);
  for (const not of [server("online"), server("offline", true), server("draining", true)]) {
    assert.equal(runsServices(not), false, `${not.status}, ${not.runs_services}`);
  }
});

test("says where a service is backed up and when, and that nothing is once the team's bucket changed", () => {
  assert.equal(backedUpTo(service({ has_backup_config: false })), "Nothing is backed up yet");
  assert.equal(backedUpTo(service({ backup_bucket: "dumps" })), "dumps, a bucket you chose");
  const teams = service({ backup_bucket: "acme-weft", own_bucket: true, backup_schedule: "0 4 * * *" });
  assert.equal(backedUpTo(teams), "The team's bucket, acme-weft");
  assert.equal(
    backedUpTo({ ...teams, bucket_changed: true }),
    "Nothing is backed up: acme-weft is not the team's bucket any more. Choose a bucket again.",
  );
  assert.equal(backedUpWhen(teams), "On the schedule 0 4 * * *, and when asked");
  assert.equal(backedUpWhen(service()), "Only when asked: it has no schedule");
});

test("says what a link changed and what is deployed again for it", () => {
  const did = { service: service(), project: "shop", environments: ["production"] };
  assert.equal(afterRewiring(did, "Linked"), "Linked shop: its variables set in production.");
  const redeploys = [
    { environment: "production", branch: "main", commit: "abc", url: "https://shop.example" } as const,
  ];
  assert.equal(
    afterRewiring({ ...did, redeploys }, "Unlinked"),
    "Unlinked shop: its variables taken out of production. Deploying production again with the change.",
  );
  assert.equal(afterRewiring({ ...did, environments: [] }, "Linked"), "Linked shop: no variable changed.");
  assert.equal(
    afterRewiring({ ...did, kept: ["One was left.", "Another was left."] }, "Linked"),
    "Linked shop: its variables set in production.\nOne was left.\nAnother was left.",
  );
});

test("says before it is done what an unlink, a delete and a restore take away", () => {
  assert.match(unlinking(service(), "shop"), /^shop loses the variables shop-db set in it/);
  const both = deleting(service({ projects: ["shop", "blog"] }));
  assert.match(
    both,
    /^Everything shop-db holds goes with it\. shop and blog lose the variables it set, and are deployed/,
  );
  assert.match(both, /completed backups stay, for another neon service/);
  assert.doesNotMatch(deleting(service({ projects: [] })), /variables/);
  assert.match(restoring(service(), backup("shop-db")), /^Everything shop-db holds now is replaced by backup bak_1\./);
  assert.match(restoring(service(), backup("old-db")), /backup bak_1 of old-db\./);
});
