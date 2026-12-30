// Generated from weft_contracts::OPERATIONS (marketplace.*): do not edit. After changing an operation, run
// `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).

import type { OperationSpec, Route } from "./operations.ts";

/** What each marketplace operation takes. */
export interface MarketplaceInputs {
  "marketplace.catalog": Record<string, never>;
  "marketplace.list": Record<string, never>;
  "marketplace.show": { service: string };
  "marketplace.provision": { template: string; name: string; server?: string };
  "marketplace.delete": { service: string; without_backup?: boolean; dry_run?: boolean; no_redeploy?: boolean };
  "marketplace.link": { service: string; project: string; environment?: string; dry_run?: boolean; no_redeploy?: boolean };
  "marketplace.unlink": { service: string; project: string; environment?: string; dry_run?: boolean; no_redeploy?: boolean };
  "marketplace.backup_config": { service: string; own_bucket?: boolean; endpoint?: string; region?: string; bucket?: string; access_key?: string; secret?: string; prefix?: string; schedule?: string };
  "marketplace.backup": { service: string };
  "marketplace.backups": { service: string };
  "marketplace.restore": { service: string; backup: string };
}

export const MARKETPLACE_ROUTES: {
  readonly [Id in keyof MarketplaceInputs]: Route;
} = {
  "marketplace.catalog": "GET /v1/marketplace/catalog",
  "marketplace.list": "GET /v1/marketplace/services",
  "marketplace.show": "GET /v1/marketplace/services/{service}",
  "marketplace.provision": "POST /v1/marketplace/services template name server?",
  "marketplace.delete": "DELETE /v1/marketplace/services/{service} without_backup? dry_run? no_redeploy?",
  "marketplace.link": "PUT /v1/marketplace/services/{service}/links/{project} environment? dry_run? no_redeploy?",
  "marketplace.unlink": "DELETE /v1/marketplace/services/{service}/links/{project} environment? dry_run? no_redeploy?",
  "marketplace.backup_config": "PUT /v1/marketplace/services/{service}/backup own_bucket? endpoint? region? bucket? access_key? secret? prefix? schedule?",
  "marketplace.backup": "POST /v1/marketplace/services/{service}/backups",
  "marketplace.backups": "GET /v1/marketplace/services/{service}/backups",
  "marketplace.restore": "POST /v1/marketplace/services/{service}/restore backup",
};

export const MARKETPLACE_OPERATIONS: { readonly [Id in keyof MarketplaceInputs]: OperationSpec } = {
  "marketplace.catalog": { id: "marketplace.catalog", method: "GET", path: "/v1/marketplace/catalog", does: "reads", summary: "Browse curated marketplace templates (Available and Coming Soon)", inputs: [] },
  "marketplace.list": { id: "marketplace.list", method: "GET", path: "/v1/marketplace/services", does: "reads", summary: "List the team's provisioned marketplace services", inputs: [] },
  "marketplace.show": { id: "marketplace.show", method: "GET", path: "/v1/marketplace/services/{service}", does: "reads", summary: "Show one marketplace service, its links, and whether BYO-S3 backup is configured", inputs: [{ name: "service", summary: "The marketplace service's name", required: true, flag: false }] },
  "marketplace.provision": { id: "marketplace.provision", method: "POST", path: "/v1/marketplace/services", does: "adds", summary: "Provision an Available marketplace template on the team. Its data is on one server alone: if that server is lost, only its backups remain (Coming soon: nothing can be provisioned yet)", inputs: [{ name: "template", summary: "Catalog id of a template the catalog lists as available", required: true, flag: false }, { name: "name", summary: "Lowercase letters, digits and hyphens, up to 30", required: true, flag: false }, { name: "server", summary: "The id of the server to put it on; left out, the one with the most free memory that can run it", required: false, flag: false }] },
  "marketplace.delete": { id: "marketplace.delete", method: "DELETE", path: "/v1/marketplace/services/{service}", does: "overwrites", summary: "Delete a marketplace service once one last backup of it is complete, and not at all if that fails; what apps write while it is made may not be in it. Its backups stay, and another service of its template can be restored from them", inputs: [{ name: "service", summary: "The marketplace service's name", required: true, flag: false }, { name: "without_backup", summary: "Delete it without a last backup: what was written since its newest complete one is lost", required: false, flag: true }, { name: "dry_run", summary: "Say what would happen, and change nothing", required: false, flag: true }, { name: "no_redeploy", summary: "Change the variable only: what runs keeps its values until its next deploy", required: false, flag: true }] },
  "marketplace.link": { id: "marketplace.link", method: "PUT", path: "/v1/marketplace/services/{service}/links/{project}", does: "overwrites", summary: "Link a service to a project and auto-wire its exported env vars (e.g. DATABASE_URL), never in place of one the project has (Coming soon: nothing can be provisioned yet)", inputs: [{ name: "service", summary: "The marketplace service's name", required: true, flag: false }, { name: "project", summary: "A project's name", required: true, flag: false }, { name: "environment", summary: "production, preview, or both (default production: a preview would share its data)", required: false, flag: false }, { name: "dry_run", summary: "Say what would happen, and change nothing", required: false, flag: true }, { name: "no_redeploy", summary: "Change the variable only: what runs keeps its values until its next deploy", required: false, flag: true }] },
  "marketplace.unlink": { id: "marketplace.unlink", method: "DELETE", path: "/v1/marketplace/services/{service}/links/{project}", does: "overwrites", summary: "Unlink a project and remove the env vars this service injected", inputs: [{ name: "service", summary: "The marketplace service's name", required: true, flag: false }, { name: "project", summary: "A project's name", required: true, flag: false }, { name: "environment", summary: "production, preview, or both (default wherever it is linked)", required: false, flag: false }, { name: "dry_run", summary: "Say what would happen, and change nothing", required: false, flag: true }, { name: "no_redeploy", summary: "Change the variable only: what runs keeps its values until its next deploy", required: false, flag: true }] },
  "marketplace.backup_config": { id: "marketplace.backup_config", method: "PUT", path: "/v1/marketplace/services/{service}/backup", does: "overwrites", summary: "Say where a stateful marketplace service is backed up to: the team's own bucket, or another with its key (Coming soon: nothing can be provisioned yet)", inputs: [{ name: "service", summary: "The marketplace service's name", required: true, flag: false }, { name: "own_bucket", summary: "Use the bucket the team has connected, with its key: whoever can read it can read the backups. Give no endpoint, region, bucket, prefix or key with it", required: false, flag: true }, { name: "endpoint", summary: "S3 endpoint URL; needed without own_bucket, as are region, bucket, access_key and secret", required: false, flag: false }, { name: "region", summary: "S3 region", required: false, flag: false }, { name: "bucket", summary: "Bucket name", required: false, flag: false }, { name: "access_key", summary: "Access key id", required: false, flag: false }, { name: "secret", summary: "Secret access key", required: false, flag: false }, { name: "prefix", summary: "Optional object prefix", required: false, flag: false }, { name: "schedule", summary: "Cron for scheduled backups. Left out, a schedule it had is gone and it is backed up only when asked", required: false, flag: false }] },
  "marketplace.backup": { id: "marketplace.backup", method: "POST", path: "/v1/marketplace/services/{service}/backups", does: "adds", summary: "Start an on-demand backup to the service's BYO-S3 bucket (Coming soon: nothing can be provisioned yet)", inputs: [{ name: "service", summary: "The marketplace service's name", required: true, flag: false }] },
  "marketplace.backups": { id: "marketplace.backups", method: "GET", path: "/v1/marketplace/services/{service}/backups", does: "reads", summary: "List a marketplace service's backups, and those that deleted services of its template left (newest first)", inputs: [{ name: "service", summary: "The marketplace service's name", required: true, flag: false }] },
  "marketplace.restore": { id: "marketplace.restore", method: "POST", path: "/v1/marketplace/services/{service}/restore", does: "overwrites", summary: "Restore a marketplace service from a completed backup in its bucket, in place of what it holds (Coming soon: nothing can be provisioned yet)", inputs: [{ name: "service", summary: "The marketplace service's name", required: true, flag: false }, { name: "backup", summary: "Backup id (bak_…)", required: true, flag: false }] },
};
