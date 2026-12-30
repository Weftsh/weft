// Generated from weft_contracts::OPERATIONS: do not edit. After changing an operation, run
// `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).

import {
  MARKETPLACE_OPERATIONS,
  MARKETPLACE_ROUTES,
  type MarketplaceInputs,
} from "./marketplace-operations.ts";
import type { OperatorOperationId, TokenOperationId } from "./operator-routes.ts";
import {
  WEBHOOK_OPERATIONS,
  WEBHOOK_ROUTES,
  type WebhookInputs,
} from "./webhook-operations.ts";

export type Method = "GET" | "POST" | "PUT" | "DELETE";

export interface InputSpec {
  readonly name: string;
  readonly summary: string;
  readonly required: boolean;
  readonly flag: boolean;
}

export interface OperationSpec {
  readonly id: OperationId;
  readonly method: Method;
  readonly path: string;
  /** What it does to what it touches (`Operation::effect`): what the buttons left to a person are judged by. */
  readonly does: "reads" | "links" | "hands_out" | "adds" | "opens" | "overwrites";
  readonly summary: string;
  readonly inputs: readonly InputSpec[];
}

/** What each operation takes: a path placeholder, a body field, or a query parameter. */
export interface Inputs extends MarketplaceInputs, WebhookInputs {
  "abuse.list": Record<string, never>;
  "abuse.takedown": { project: string; reason: string };
  "abuse.restore": { project: string };
  "abuse.dismiss": { report: string };
  "access.show": { name: string };
  "access.allow": { name: string; who: string };
  "access.deny": { name: string; who: string };
  "access.protect_production": { name: string; protect: string };
  "access.private": { name: string; private: string };
  "share.create": { name: string; branch?: string; days?: string };
  "share_links.list": { name: string };
  "share_links.revoke": { name: string; id: string };
  "agents.rollout": Record<string, never>;
  "agents.halt": Record<string, never>;
  "secret_key.status": Record<string, never>;
  "blobs.upload": { name: string; path: string };
  "blobs.url": { name: string; path: string; expires?: string };
  "blobs.list": { name: string; prefix?: string };
  "blobs.delete": { name: string; path: string };
  "uploads.create": { name: string; bytes: string; sha256: string };
  "clouds.connect": { provider: string; region: string; max_servers: string; token: string; size?: string; leave_servers?: boolean };
  "clouds.list": Record<string, never>;
  "clouds.disconnect": { provider: string };
  "clouds.scaling": { provider: string; mode: string };
  "clouds.limit": { provider: string; max_servers: string };
  "clouds.size": { provider: string; size: string };
  "clouds.sizes": { provider: string };
  "clouds.sizes_for_token": { provider: string; region: string; token: string };
  "activity.list": Record<string, never>;
  "servers.label": { id: string; labels: string };
  "servers.weft_logs": { id: string; weft_logs: string };
  "servers.create": { provider: string };
  "servers.destroy": { id: string };
  "billing.show": Record<string, never>;
  "billing.checkout": { promo_code?: string };
  "billing.portal": Record<string, never>;
  "referrals.show": Record<string, never>;
  "referrals.copied": Record<string, never>;
  "edge.show": Record<string, never>;
  "edge.enable": { cloud: string };
  "edge.disable": Record<string, never>;
  "firewall.show": { name: string };
  "firewall.block": { name: string; range: string };
  "firewall.allow": { name: string; range: string };
  "firewall.remove": { name: string; range: string };
  "firewall.limit": { name: string; requests: string; per?: string };
  "firewall.cloudflare": { name: string; state: string };
  "networks.list": Record<string, never>;
  "networks.show": { network: string };
  "networks.create": { name: string };
  "networks.delete": { network: string };
  "networks.add": { network: string; project: string };
  "networks.remove": { network: string; project: string };
  "networks.previews_reach_production": { network: string; state: string };
  "github.repositories": Record<string, never>;
  "jobs.enqueue": { name: string; path: string; payload?: string; delay?: string; attempts?: string };
  "jobs.list": { name: string };
  "app_key.get": { name: string };
  "app_key.rotate": { name: string };
  "storage.connect": { endpoint: string; region: string; bucket: string; prefix?: string; access_key_id: string; secret_access_key: string };
  "storage.show": Record<string, never>;
  "storage.disconnect": Record<string, never>;
  "storage.policy": { bucket: string; prefix?: string };
  "projects.create": { name: string; repo: string; root_directory?: string; production_branch?: string; dockerfile_path?: string; node_version?: string };
  "import.vercel": { vercel_project: string; vercel_token: string; vercel_team?: string; name?: string };
  "projects.list": Record<string, never>;
  "projects.get": { name: string };
  "projects.update": { name: string; root_directory?: string; production_branch?: string; freeze_previews?: string; freeze_production?: string; memory_production?: string; memory_previews?: string; install_command?: string; build_command?: string; output_directory?: string; dev_command?: string; dockerfile_path?: string; node_version?: string; branch_previews_enabled?: string; auto_deploy?: string; worker_only?: string; uptime_alerts_enabled?: string; uptime_recovery_alerts?: string; downtime_alert_delay_seconds?: string; pause_alerts_during_deploy?: string };
  "projects.delete": { name: string };
  "projects.stop": { name: string };
  "projects.start": { name: string };
  "deployments.create": { name: string; branch?: string; commit?: string; upload?: string; dry_run?: boolean };
  "deployments.list": { name: string };
  "deployments.logs": { name: string; id: string; after?: string; lines?: string };
  "deployments.promote": { name: string; id: string };
  "projects.rollback": { name: string };
  "previews.remove": { name: string; branch: string };
  "env.list": { name: string };
  "env.set": { name: string; key: string; value: string; environments?: string; only?: boolean; dry_run?: boolean; no_redeploy?: boolean };
  "env.unset": { name: string; key: string; dry_run?: boolean; no_redeploy?: boolean };
  "env.pull": { name: string; environment: string };
  "env.copy_from": { name: string; from: string; environment: string; keys?: string; overwrite?: boolean; dry_run?: boolean; no_redeploy?: boolean };
  "env.export": { name: string; environment: string };
  "domains.add": { name: string; domain: string };
  "domains.list": { name: string };
  "domains.remove": { name: string; domain: string };
  "bypass.create": { name: string; scope?: string };
  "bypass.list": { name: string };
  "bypass.revoke": { name: string; id: string };
  "logs.get": { name: string; after?: string; lines?: string };
  "logs.whole": { name: string };
  "runs.create": { name: string; command: string; deployment?: string };
  "runs.get": { name: string; id: string; after?: string };
  "metrics.get": { name: string; deployment?: string; minutes?: string };
  "metrics.full": { name: string };
  "uptime.get": { name: string };
  "auth.whoami": Record<string, never>;
  "members.add": { login: string };
  "members.list": Record<string, never>;
  "members.remove": { login: string };
  "servers.connect": { host: string; user?: string; port?: string; keep_key?: boolean };
  "servers.install_script": { id: string };
  "servers.install": { id: string; password?: string; keep_key?: boolean };
  "servers.list": Record<string, never>;
  "servers.diagnose": { id: string };
  "servers.remove": { id: string };
  "servers.drain": { id: string };
  "servers.undrain": { id: string };
  "servers.rotate_key": { id: string };
  "servers.revoke_key": { id: string };
  "tokens.create": { name: string; project: string; reach?: string; days?: string };
  "tokens.list": Record<string, never>;
  "tokens.revoke": { id: string };
  "alerts.list": Record<string, never>;
  "alerts.add": { address: string };
  "alerts.remove": { address: string };
  "alerts.settings.get": Record<string, never>;
  "alerts.settings.update": { downtime_alert_delay_seconds?: string; pause_alerts_during_deploy?: string };
}

export type OperationId = keyof Inputs;

/** What a browser's session may be allowed, as a member of a team. */
export type SessionOperationId = Exclude<OperationId, OperatorOperationId | TokenOperationId>;

/** What a request needs: method, path, and the names of the inputs not in its path, `?` after one that may be left out. */
export const ROUTES: { readonly [Id in SessionOperationId]: readonly [Method, string, ...string[]] } = {
  "access.show": ["GET", "/v1/projects/{name}/access"],
  "access.allow": ["POST", "/v1/projects/{name}/access/allow", "who"],
  "access.deny": ["POST", "/v1/projects/{name}/access/deny", "who"],
  "access.protect_production": ["PUT", "/v1/projects/{name}/access/production", "protect"],
  "access.private": ["PUT", "/v1/projects/{name}/access/private", "private"],
  "share.create": ["POST", "/v1/projects/{name}/share", "branch?", "days?"],
  "share_links.list": ["GET", "/v1/projects/{name}/share-links"],
  "share_links.revoke": ["DELETE", "/v1/projects/{name}/share-links/{id}"],
  "blobs.upload": ["POST", "/v1/projects/{name}/blobs", "path"],
  "blobs.url": ["GET", "/v1/projects/{name}/blobs/url", "path", "expires?"],
  "blobs.list": ["GET", "/v1/projects/{name}/blobs", "prefix?"],
  "blobs.delete": ["DELETE", "/v1/projects/{name}/blobs", "path"],
  "uploads.create": ["POST", "/v1/projects/{name}/uploads", "bytes", "sha256"],
  "clouds.connect": ["POST", "/v1/clouds", "provider", "region", "max_servers", "token", "size?", "leave_servers?"],
  "clouds.list": ["GET", "/v1/clouds"],
  "clouds.disconnect": ["DELETE", "/v1/clouds/{provider}"],
  "clouds.scaling": ["PUT", "/v1/clouds/{provider}/scaling", "mode"],
  "clouds.limit": ["PUT", "/v1/clouds/{provider}/limit", "max_servers"],
  "clouds.size": ["PUT", "/v1/clouds/{provider}/size", "size"],
  "clouds.sizes": ["GET", "/v1/clouds/{provider}/sizes"],
  "clouds.sizes_for_token": ["POST", "/v1/clouds/sizes", "provider", "region", "token"],
  "activity.list": ["GET", "/v1/activity"],
  "servers.label": ["PUT", "/v1/servers/{id}/labels", "labels"],
  "servers.weft_logs": ["PUT", "/v1/servers/{id}/weft-logs", "weft_logs"],
  "servers.create": ["POST", "/v1/clouds/{provider}/servers"],
  "servers.destroy": ["DELETE", "/v1/servers/{id}"],
  "billing.show": ["GET", "/v1/billing"],
  "billing.checkout": ["POST", "/v1/billing/checkout", "promo_code?"],
  "billing.portal": ["POST", "/v1/billing/portal"],
  "referrals.show": ["GET", "/v1/referrals"],
  "referrals.copied": ["POST", "/v1/referrals/copied"],
  "edge.show": ["GET", "/v1/edge"],
  "edge.enable": ["POST", "/v1/edge", "cloud"],
  "edge.disable": ["DELETE", "/v1/edge"],
  "firewall.show": ["GET", "/v1/projects/{name}/firewall"],
  "firewall.block": ["POST", "/v1/projects/{name}/firewall/block", "range"],
  "firewall.allow": ["POST", "/v1/projects/{name}/firewall/allow", "range"],
  "firewall.remove": ["POST", "/v1/projects/{name}/firewall/remove", "range"],
  "firewall.limit": ["PUT", "/v1/projects/{name}/firewall/limit", "requests", "per?"],
  "firewall.cloudflare": ["PUT", "/v1/projects/{name}/firewall/cloudflare", "state"],
  "networks.list": ["GET", "/v1/networks"],
  "networks.show": ["GET", "/v1/networks/{network}"],
  "networks.create": ["POST", "/v1/networks", "name"],
  "networks.delete": ["DELETE", "/v1/networks/{network}"],
  "networks.add": ["POST", "/v1/networks/{network}/projects", "project"],
  "networks.remove": ["DELETE", "/v1/networks/{network}/projects/{project}"],
  "networks.previews_reach_production": ["PUT", "/v1/networks/{network}/previews-reach-production", "state"],
  "github.repositories": ["GET", "/v1/github/repositories"],
  "jobs.enqueue": ["POST", "/v1/projects/{name}/jobs", "path", "payload?", "delay?", "attempts?"],
  "jobs.list": ["GET", "/v1/projects/{name}/jobs"],
  "app_key.get": ["GET", "/v1/projects/{name}/app-key"],
  "app_key.rotate": ["POST", "/v1/projects/{name}/app-key/rotate"],
  "storage.connect": ["PUT", "/v1/storage", "endpoint", "region", "bucket", "prefix?", "access_key_id", "secret_access_key"],
  "storage.show": ["GET", "/v1/storage"],
  "storage.disconnect": ["DELETE", "/v1/storage"],
  "storage.policy": ["GET", "/v1/storage/policy", "bucket", "prefix?"],
  "projects.create": ["POST", "/v1/projects", "name", "repo", "root_directory?", "production_branch?", "dockerfile_path?", "node_version?"],
  "import.vercel": ["POST", "/v1/import/vercel", "vercel_project", "vercel_token", "vercel_team?", "name?"],
  "projects.list": ["GET", "/v1/projects"],
  "projects.get": ["GET", "/v1/projects/{name}"],
  "projects.update": ["PUT", "/v1/projects/{name}", "root_directory?", "production_branch?", "freeze_previews?", "freeze_production?", "memory_production?", "memory_previews?", "install_command?", "build_command?", "output_directory?", "dev_command?", "dockerfile_path?", "node_version?", "branch_previews_enabled?", "auto_deploy?", "worker_only?", "uptime_alerts_enabled?", "uptime_recovery_alerts?", "downtime_alert_delay_seconds?", "pause_alerts_during_deploy?"],
  "projects.delete": ["DELETE", "/v1/projects/{name}"],
  "projects.stop": ["POST", "/v1/projects/{name}/stop"],
  "projects.start": ["POST", "/v1/projects/{name}/start"],
  "deployments.create": ["POST", "/v1/projects/{name}/deployments", "branch?", "commit?", "upload?", "dry_run?"],
  "deployments.list": ["GET", "/v1/projects/{name}/deployments"],
  "deployments.logs": ["GET", "/v1/projects/{name}/deployments/{id}/logs", "after?", "lines?"],
  "deployments.promote": ["POST", "/v1/projects/{name}/deployments/{id}/promote"],
  "projects.rollback": ["POST", "/v1/projects/{name}/rollback"],
  "previews.remove": ["POST", "/v1/projects/{name}/previews/remove", "branch"],
  "env.list": ["GET", "/v1/projects/{name}/env"],
  "env.set": ["PUT", "/v1/projects/{name}/env/{key}", "value", "environments?", "only?", "dry_run?", "no_redeploy?"],
  "env.unset": ["DELETE", "/v1/projects/{name}/env/{key}", "dry_run?", "no_redeploy?"],
  "env.copy_from": ["POST", "/v1/projects/{name}/env/copy-from", "from", "environment", "keys?", "overwrite?", "dry_run?", "no_redeploy?"],
  "env.export": ["POST", "/v1/projects/{name}/env/export", "environment"],
  "domains.add": ["POST", "/v1/projects/{name}/domains", "domain"],
  "domains.list": ["GET", "/v1/projects/{name}/domains"],
  "domains.remove": ["DELETE", "/v1/projects/{name}/domains/{domain}"],
  "bypass.create": ["POST", "/v1/projects/{name}/bypass-tokens", "scope?"],
  "bypass.list": ["GET", "/v1/projects/{name}/bypass-tokens"],
  "bypass.revoke": ["DELETE", "/v1/projects/{name}/bypass-tokens/{id}"],
  "logs.get": ["GET", "/v1/projects/{name}/logs", "after?", "lines?"],
  "logs.whole": ["GET", "/v1/projects/{name}/logs/whole"],
  "runs.get": ["GET", "/v1/projects/{name}/runs/{id}", "after?"],
  "metrics.get": ["GET", "/v1/projects/{name}/metrics", "deployment?", "minutes?"],
  "metrics.full": ["GET", "/v1/projects/{name}/metrics/full"],
  "uptime.get": ["GET", "/v1/projects/{name}/uptime"],
  "auth.whoami": ["GET", "/v1/me"],
  "members.list": ["GET", "/v1/members"],
  "members.remove": ["DELETE", "/v1/members/{login}"],
  "servers.connect": ["POST", "/v1/servers", "host", "user?", "port?", "keep_key?"],
  "servers.install": ["POST", "/v1/servers/{id}/install", "password?", "keep_key?"],
  "servers.list": ["GET", "/v1/servers"],
  "servers.diagnose": ["GET", "/v1/servers/{id}/diagnose"],
  "servers.remove": ["POST", "/v1/servers/{id}/remove"],
  "servers.drain": ["POST", "/v1/servers/{id}/drain"],
  "servers.undrain": ["POST", "/v1/servers/{id}/undrain"],
  "servers.rotate_key": ["POST", "/v1/servers/{id}/rotate-key"],
  "servers.revoke_key": ["POST", "/v1/servers/{id}/revoke-key"],
  "tokens.list": ["GET", "/v1/tokens"],
  "tokens.revoke": ["DELETE", "/v1/tokens/{id}"],
  "alerts.list": ["GET", "/v1/alerts"],
  "alerts.add": ["POST", "/v1/alerts", "address"],
  "alerts.remove": ["DELETE", "/v1/alerts/{address}"],
  "alerts.settings.get": ["GET", "/v1/alerts/settings"],
  "alerts.settings.update": ["PUT", "/v1/alerts/settings", "downtime_alert_delay_seconds?", "pause_alerts_during_deploy?"],
  ...MARKETPLACE_ROUTES,
  ...WEBHOOK_ROUTES,
};

export const OPERATIONS: { readonly [Id in OperationId]: OperationSpec } = {
  "abuse.list": { id: "abuse.list", method: "GET", path: "/v1/abuse", does: "reads", summary: "Show the reports of abuse waiting to be read, of every team, and the projects taken down, with why", inputs: [] },
  "abuse.takedown": { id: "abuse.takedown", method: "POST", path: "/v1/abuse/takedowns/{project}", does: "overwrites", summary: "Take a project down: its names leave DNS and its servers stop serving and running it within a minute, deploys are refused, its open reports close, and its team is shown why", inputs: [{ name: "project", summary: "The project: its address, its team and name (`team_acme/shop`), its id, or its name while one team alone has it", required: true, flag: false }, { name: "reason", summary: "Why, in words its team is shown: \"Phishing for a bank's customers\"", required: true, flag: false }] },
  "abuse.restore": { id: "abuse.restore", method: "DELETE", path: "/v1/abuse/takedowns/{project}", does: "adds", summary: "Put a project taken down back: its names and routes return, and the reputation check leaves it alone from then", inputs: [{ name: "project", summary: "The project: its address, its team and name (`team_acme/shop`), its id, or its name while one team alone has it", required: true, flag: false }] },
  "abuse.dismiss": { id: "abuse.dismiss", method: "POST", path: "/v1/abuse/reports/{report}/dismiss", does: "overwrites", summary: "Close a report of abuse with nothing done: the app was not what it said", inputs: [{ name: "report", summary: "The report's id, from `weft abuse`", required: true, flag: false }] },
  "access.show": { id: "access.show", method: "GET", path: "/v1/projects/{name}/access", does: "reads", summary: "Who may open a project's previews, and whether production asks for sign-in too", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "access.allow": { id: "access.allow", method: "POST", path: "/v1/projects/{name}/access/allow", does: "opens", summary: "Let someone into a project's previews: its team members, a GitHub org, team or user", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "who", summary: "team-members, org:<org>, team:<org>/<team>, user:<login> (as GitHub names them) or share-links", required: true, flag: false }] },
  "access.deny": { id: "access.deny", method: "POST", path: "/v1/projects/{name}/access/deny", does: "overwrites", summary: "Stop letting someone into a project's previews; whoever is signed in is checked on their next request", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "who", summary: "team-members, org:<org>, team:<org>/<team>, user:<login> (as GitHub names them) or share-links", required: true, flag: false }] },
  "access.protect_production": { id: "access.protect_production", method: "PUT", path: "/v1/projects/{name}/access/production", does: "overwrites", summary: "Ask for sign-in on production too (on), or leave production public (off)", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "protect", summary: "on or off", required: true, flag: false }] },
  "access.private": { id: "access.private", method: "PUT", path: "/v1/projects/{name}/access/private", does: "overwrites", summary: "Give a project no public address (on): no visitor reaches it, only the projects in a private network with it, at http://<project>.internal; or give it its address back (off)", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "private", summary: "on or off", required: true, flag: false }] },
  "share.create": { id: "share.create", method: "POST", path: "/v1/projects/{name}/share", does: "opens", summary: "A link that opens a branch's preview for someone without GitHub, until it runs out", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "branch", summary: "The branch whose preview it opens [default: the project's production branch]", required: false, flag: false }, { name: "days", summary: "How many days it lasts, up to 30 [default: 7]", required: false, flag: false }] },
  "share_links.list": { id: "share_links.list", method: "GET", path: "/v1/projects/{name}/share-links", does: "reads", summary: "List a project's share links that have not run out: the branch, who made each and until when, and who revoked one (never the links themselves)", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "share_links.revoke": { id: "share_links.revoke", method: "DELETE", path: "/v1/projects/{name}/share-links/{id}", does: "overwrites", summary: "Stop one share link, in browsers that already opened it too; the project's other links go on working. Routers refuse it from their next refresh", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "id", summary: "The link's id (shl_…), from `weft share-links list` or what `weft share` printed", required: true, flag: false }] },
  "agents.rollout": { id: "agents.rollout", method: "GET", path: "/v1/agents/rollout", does: "reads", summary: "Show the agent release servers are moving to: its stage, each server that took it and how it went, and the servers that must be installed again to move", inputs: [] },
  "agents.halt": { id: "agents.halt", method: "POST", path: "/v1/agents/rollout/halt", does: "overwrites", summary: "The kill switch: no server takes the agent release from now on, and those that did go back to the version they ran before", inputs: [] },
  "secret_key.status": { id: "secret_key.status", method: "GET", path: "/v1/secret-key", does: "reads", summary: "Show where a change of the control plane's secret key stands: the keys it holds, and the values, servers and deployments still under the key before, until it may be removed", inputs: [] },
  "blobs.upload": { id: "blobs.upload", method: "POST", path: "/v1/projects/{name}/blobs", does: "overwrites", summary: "A URL to PUT a file to, in the team's own bucket, for 15 minutes: the file goes straight there, never through Weft, and replaces any file at that path", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "path", summary: "Where the file is within the project: letters, digits, `.`, `_`, `-` and `=`, in parts separated by `/`, such as avatars/ada.png", required: true, flag: false }] },
  "blobs.url": { id: "blobs.url", method: "GET", path: "/v1/projects/{name}/blobs/url", does: "links", summary: "A URL anyone holding it can GET a file from, straight from the team's own bucket, until it expires", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "path", summary: "Where the file is within the project: letters, digits, `.`, `_`, `-` and `=`, in parts separated by `/`, such as avatars/ada.png", required: true, flag: false }, { name: "expires", summary: "Seconds the URL lasts, 1 to 604800 (7 days) [default: 3600]", required: false, flag: false }] },
  "blobs.list": { id: "blobs.list", method: "GET", path: "/v1/projects/{name}/blobs", does: "reads", summary: "A project's files, by path, with their sizes and when each was written: the first thousand", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "prefix", summary: "List only the paths that start with this, such as avatars/ [default: every path]", required: false, flag: false }] },
  "blobs.delete": { id: "blobs.delete", method: "DELETE", path: "/v1/projects/{name}/blobs", does: "overwrites", summary: "Remove a file from the project's blobs; removing one that is not there is done too", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "path", summary: "Where the file is within the project: letters, digits, `.`, `_`, `-` and `=`, in parts separated by `/`, such as avatars/ada.png", required: true, flag: false }] },
  "uploads.create": { id: "uploads.create", method: "POST", path: "/v1/projects/{name}/uploads", does: "adds", summary: "Where to PUT a folder's packed archive (a gzipped tar of it under build/) to deploy it, for 15 minutes: the team's own bucket, by a signed URL, or the control plane when the team has none. `weft deploy --folder` packs, sends and deploys in one command", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "bytes", summary: "The archive's size in bytes, at most 104857600 (100 MB)", required: true, flag: false }, { name: "sha256", summary: "The archive's SHA-256, as 64 lowercase hex digits", required: true, flag: false }] },
  "clouds.connect": { id: "clouds.connect", method: "POST", path: "/v1/clouds", does: "overwrites", summary: "Connect a DigitalOcean, Hetzner or Vultr account so Weft can create servers in it", inputs: [{ name: "provider", summary: "digitalocean, hetzner or vultr", required: true, flag: false }, { name: "region", summary: "Where to create servers, as the provider names it (fra1, nbg1, ams)", required: true, flag: false }, { name: "max_servers", summary: "The most servers Weft may run in the account", required: true, flag: false }, { name: "token", summary: "An API token for the account, allowed to create and delete servers", required: true, flag: false }, { name: "size", summary: "The size of the servers Weft makes there, as the provider names it [default: 2 vCPUs and about 4 GB]", required: false, flag: false }, { name: "leave_servers", summary: "Connect again with a token that does not see the servers Weft made: they are gone, or yours to remove at the provider", required: false, flag: true }] },
  "clouds.list": { id: "clouds.list", method: "GET", path: "/v1/clouds", does: "reads", summary: "List the connected cloud accounts and the servers Weft made in each", inputs: [] },
  "clouds.disconnect": { id: "clouds.disconnect", method: "DELETE", path: "/v1/clouds/{provider}", does: "overwrites", summary: "Forget a cloud account's token, once Weft runs no servers in it", inputs: [{ name: "provider", summary: "digitalocean, hetzner or vultr", required: true, flag: false }] },
  "clouds.scaling": { id: "clouds.scaling", method: "PUT", path: "/v1/clouds/{provider}/scaling", does: "overwrites", summary: "Set how the autoscaler treats a cloud account: on, dry-run (only says what it would do) or off", inputs: [{ name: "provider", summary: "digitalocean, hetzner or vultr", required: true, flag: false }, { name: "mode", summary: "on, dry-run or off", required: true, flag: false }] },
  "clouds.limit": { id: "clouds.limit", method: "PUT", path: "/v1/clouds/{provider}/limit", does: "overwrites", summary: "Set the most servers Weft may run in a connected cloud account, never below those it runs there, and say what that costs a month at most", inputs: [{ name: "provider", summary: "digitalocean, hetzner or vultr", required: true, flag: false }, { name: "max_servers", summary: "The most servers Weft may run in the account", required: true, flag: false }] },
  "clouds.size": { id: "clouds.size", method: "PUT", path: "/v1/clouds/{provider}/size", does: "overwrites", summary: "Set the size of the servers Weft makes in a connected cloud account from now on, as the provider names it; empty goes back to the size Weft picks", inputs: [{ name: "provider", summary: "digitalocean, hetzner or vultr", required: true, flag: false }, { name: "size", summary: "The size, as the provider names it (s-4vcpu-8gb, cx32, vc2-4c-8gb); empty for the size Weft picks", required: true, flag: false }] },
  "clouds.sizes": { id: "clouds.sizes", method: "GET", path: "/v1/clouds/{provider}/sizes", does: "reads", summary: "List the sizes a connected cloud account's provider offers in its region, with vCPUs, memory, disk and monthly price", inputs: [{ name: "provider", summary: "digitalocean, hetzner or vultr", required: true, flag: false }] },
  "clouds.sizes_for_token": { id: "clouds.sizes_for_token", method: "POST", path: "/v1/clouds/sizes", does: "reads", summary: "List the sizes a provider offers in a region, with a token for the account, before it is connected; the token is used for this call alone", inputs: [{ name: "provider", summary: "digitalocean, hetzner or vultr", required: true, flag: false }, { name: "region", summary: "Where to create servers, as the provider names it (fra1, nbg1, ams)", required: true, flag: false }, { name: "token", summary: "An API token for the account, used for this call alone and never kept", required: true, flag: false }] },
  "activity.list": { id: "activity.list", method: "GET", path: "/v1/activity", does: "reads", summary: "Who changed what, newest first: every change people made, and every autoscaling action and why", inputs: [] },
  "servers.label": { id: "servers.label", method: "PUT", path: "/v1/servers/{id}/labels", does: "overwrites", summary: "Set what a server takes: production apps (prod), previews (preview) and builds (build), or some of them; with a bucket, builds go to the servers labelled build", inputs: [{ name: "id", summary: "The server's id, from `weft servers list`", required: true, flag: false }, { name: "labels", summary: "prod, preview or build, comma separated", required: true, flag: false }] },
  "servers.weft_logs": { id: "servers.weft_logs", method: "PUT", path: "/v1/servers/{id}/weft-logs", does: "overwrites", summary: "Send the log lines of Weft's own agent and router on a server to the PostHog project of whoever runs this control plane (on), or stop (off): never the logs of its apps. Every server is off until this turns it on", inputs: [{ name: "id", summary: "The server's id, from `weft servers list`", required: true, flag: false }, { name: "weft_logs", summary: "on or off", required: true, flag: false }] },
  "servers.create": { id: "servers.create", method: "POST", path: "/v1/clouds/{provider}/servers", does: "adds", summary: "Create a server in a connected cloud account; it installs Weft on its first boot", inputs: [{ name: "provider", summary: "digitalocean, hetzner or vultr", required: true, flag: false }] },
  "servers.destroy": { id: "servers.destroy", method: "DELETE", path: "/v1/servers/{id}", does: "overwrites", summary: "Destroy a server Weft created in a cloud account: refused while apps run on it or a marketplace service is on it", inputs: [{ name: "id", summary: "The server's id, from `weft servers list`", required: true, flag: false }] },
  "billing.show": { id: "billing.show", method: "GET", path: "/v1/billing", does: "reads", summary: "Show the team's plan: whether this control plane bills, where the plan stands, the servers it counts, what a month costs, and whether the team may deploy now", inputs: [] },
  "billing.checkout": { id: "billing.checkout", method: "POST", path: "/v1/billing/checkout", does: "adds", summary: "Get a Stripe Checkout link to pay for the plan at: $5 a month with 2 servers, $3 for each after, prorated. Asked again, the same link; with a promotion code, a new one, and the link before closes", inputs: [{ name: "promo_code", summary: "Optional Stripe promotion code; only a 100% off forever code skips collecting a card", required: false, flag: false }] },
  "billing.portal": { id: "billing.portal", method: "POST", path: "/v1/billing/portal", does: "links", summary: "Get a link to Stripe's billing portal, where the card is changed, invoices read and the plan cancelled", inputs: [] },
  "referrals.show": { id: "referrals.show", method: "GET", path: "/v1/referrals", does: "reads", summary: "Show this member's referral link, how many people signed up with it, how many converted to a paid plan, and how many free months they have earned", inputs: [] },
  "referrals.copied": { id: "referrals.copied", method: "POST", path: "/v1/referrals/copied", does: "adds", summary: "Record that this member copied their referral link (analytics)", inputs: [] },
  "edge.show": { id: "edge.show", method: "GET", path: "/v1/edge", does: "reads", summary: "Show edge mode: the one address every app of the team answers at, and the servers that hold it", inputs: [] },
  "edge.enable": { id: "edge.enable", method: "POST", path: "/v1/edge", does: "adds", summary: "Turn edge mode on: one permanent address every app answers at, held by an online production server in the cloud account with automatic failover standby once a second joins", inputs: [{ name: "cloud", summary: "The connected account whose servers hold it: digitalocean, hetzner or vultr", required: true, flag: false }] },
  "edge.disable": { id: "edge.disable", method: "DELETE", path: "/v1/edge", does: "overwrites", summary: "Turn edge mode off: every app answers at its own server's address again, and the address is given back two minutes after Weft's names have left it, for the provider to give to another customer. Answers each custom domain whose A record may still be the address, with the record to make in its place", inputs: [] },
  "firewall.show": { id: "firewall.show", method: "GET", path: "/v1/projects/{name}/firewall", does: "reads", summary: "The addresses a project refuses or lets in alone, and how many requests each address may send", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "firewall.block": { id: "firewall.block", method: "POST", path: "/v1/projects/{name}/firewall/block", does: "overwrites", summary: "Refuse an address or a range on every one of a project's addresses, whatever lets it in", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "range", summary: "An address (203.0.113.7) or a range (198.51.100.0/24, 2001:db8::/32)", required: true, flag: false }] },
  "firewall.allow": { id: "firewall.allow", method: "POST", path: "/v1/projects/{name}/firewall/allow", does: "overwrites", summary: "Let an address or a range in; once any is let in, every address no allow rule covers is refused", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "range", summary: "An address (203.0.113.7) or a range (198.51.100.0/24, 2001:db8::/32)", required: true, flag: false }] },
  "firewall.remove": { id: "firewall.remove", method: "POST", path: "/v1/projects/{name}/firewall/remove", does: "overwrites", summary: "Take away the rule for an address or a range, block or allow", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "range", summary: "An address (203.0.113.7) or a range (198.51.100.0/24, 2001:db8::/32)", required: true, flag: false }] },
  "firewall.limit": { id: "firewall.limit", method: "PUT", path: "/v1/projects/{name}/firewall/limit", does: "overwrites", summary: "Hold each address to a number of requests in a window, all at once if they come at once, or off", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "requests", summary: "How many requests each address may send in the window (1 to 1000000), or off", required: true, flag: false }, { name: "per", summary: "The window, in seconds, 1 to 86400 [default: 60]", required: false, flag: false }] },
  "firewall.cloudflare": { id: "firewall.cloudflare", method: "PUT", path: "/v1/projects/{name}/firewall/cloudflare", does: "overwrites", summary: "Put Cloudflare in front of a project's custom domains (served to Cloudflare alone, which is believed about who each visitor is), or take it away", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "state", summary: "on or off", required: true, flag: false }] },
  "networks.list": { id: "networks.list", method: "GET", path: "/v1/networks", does: "reads", summary: "List the team's private networks and the projects each holds", inputs: [] },
  "networks.show": { id: "networks.show", method: "GET", path: "/v1/networks/{network}", does: "reads", summary: "The projects a private network holds, and what a preview with no partner of its branch reaches", inputs: [{ name: "network", summary: "The network's name", required: true, flag: false }] },
  "networks.create": { id: "networks.create", method: "POST", path: "/v1/networks", does: "adds", summary: "Make a private network: the projects it holds reach each other at http://<project>.internal, and no other app reaches them that way", inputs: [{ name: "name", summary: "Lowercase letters, digits and hyphens, up to 30", required: true, flag: false }] },
  "networks.delete": { id: "networks.delete", method: "DELETE", path: "/v1/networks/{network}", does: "overwrites", summary: "Delete a private network: its projects no longer reach each other through it", inputs: [{ name: "network", summary: "The network's name", required: true, flag: false }] },
  "networks.add": { id: "networks.add", method: "POST", path: "/v1/networks/{network}/projects", does: "opens", summary: "Put a project in a private network: it reaches the others there, and they reach it", inputs: [{ name: "network", summary: "The network's name", required: true, flag: false }, { name: "project", summary: "A project's name", required: true, flag: false }] },
  "networks.remove": { id: "networks.remove", method: "DELETE", path: "/v1/networks/{network}/projects/{project}", does: "overwrites", summary: "Take a project out of a private network: it and the others there no longer reach each other", inputs: [{ name: "network", summary: "The network's name", required: true, flag: false }, { name: "project", summary: "A project's name", required: true, flag: false }] },
  "networks.previews_reach_production": { id: "networks.previews_reach_production", method: "PUT", path: "/v1/networks/{network}/previews-reach-production", does: "overwrites", summary: "Let a preview whose branch another project lacks call that project's production (on), or refuse it (off)", inputs: [{ name: "network", summary: "The network's name", required: true, flag: false }, { name: "state", summary: "on or off", required: true, flag: false }] },
  "github.repositories": { id: "github.repositories", method: "GET", path: "/v1/github/repositories", does: "reads", summary: "The repositories Weft's GitHub App reads for the team, private ones included, and the link to install it on more", inputs: [] },
  "jobs.enqueue": { id: "jobs.enqueue", method: "POST", path: "/v1/projects/{name}/jobs", does: "adds", summary: "Queue a background job: a payload POSTed to a path of the project's production once it is due, and again after a backoff until the app answers 2xx", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "path", summary: "Where in the app it is POSTed, from `/`: /api/email", required: true, flag: false }, { name: "payload", summary: "The body it is sent with, at most 64 KiB: JSON is sent as application/json [default: none]", required: false, flag: false }, { name: "delay", summary: "Seconds before its first delivery, at most 2592000 (30 days) [default: 0]", required: false, flag: false }, { name: "attempts", summary: "How many times at most it is delivered, 1 to 10 [default: 5]", required: false, flag: false }] },
  "jobs.list": { id: "jobs.list", method: "GET", path: "/v1/projects/{name}/jobs", does: "reads", summary: "A project's latest background jobs: where each stands, its attempts, when it is next due and how its last delivery went (never its payload)", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "app_key.get": { id: "app_key.get", method: "GET", path: "/v1/projects/{name}/app-key", does: "reads", summary: "How a project's production key (WEFT_TOKEN) stands: when it was last rotated, by whom, and whether production holds the key now in use (never the key itself)", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "app_key.rotate": { id: "app_key.rotate", method: "POST", path: "/v1/projects/{name}/app-key/rotate", does: "overwrites", summary: "Rotate a project's production key (WEFT_TOKEN) when it leaked: the old key is refused from this answer on, and production is deployed again so its app is given the new one; jobs already queued are still delivered", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "storage.connect": { id: "storage.connect", method: "PUT", path: "/v1/storage", does: "overwrites", summary: "Connect the team's own S3-compatible bucket: a write, read and delete test runs first, and a refusal names the permission the key lacks", inputs: [{ name: "endpoint", summary: "The bucket's S3 endpoint, such as https://s3.eu-central-1.amazonaws.com, https://fra1.digitaloceanspaces.com or https://<account>.r2.cloudflarestorage.com", required: true, flag: false }, { name: "region", summary: "The bucket's region, such as eu-central-1, fra1, or auto for R2", required: true, flag: false }, { name: "bucket", summary: "The bucket's name", required: true, flag: false }, { name: "prefix", summary: "Where in the bucket Weft keeps its objects: weft unless given; empty for the bucket's root", required: false, flag: false }, { name: "access_key_id", summary: "The access key's id, allowed to write, read, delete and list under the prefix", required: true, flag: false }, { name: "secret_access_key", summary: "The access key's secret (the CLI reads AWS_SECRET_ACCESS_KEY, or asks)", required: true, flag: false }] },
  "storage.show": { id: "storage.show", method: "GET", path: "/v1/storage", does: "reads", summary: "Show the team's connected bucket, never its secret, and any server it has stopped answering; or say that servers keep everything on disk", inputs: [] },
  "storage.disconnect": { id: "storage.disconnect", method: "DELETE", path: "/v1/storage", does: "overwrites", summary: "Forget the team's bucket: servers keep new objects on disk, and what is in the bucket stays there", inputs: [] },
  "storage.policy": { id: "storage.policy", method: "GET", path: "/v1/storage/policy", does: "reads", summary: "The least-privilege policy for the key Weft is given: write, read, delete and list under the prefix, and nothing else; as an IAM policy for AWS S3 and MinIO, and in R2's, Spaces' and B2's words", inputs: [{ name: "bucket", summary: "The bucket's name", required: true, flag: false }, { name: "prefix", summary: "Where in the bucket Weft keeps its objects: weft unless given; empty for the bucket's root", required: false, flag: false }] },
  "projects.create": { id: "projects.create", method: "POST", path: "/v1/projects", does: "adds", summary: "Create a project that deploys a GitHub repository", inputs: [{ name: "name", summary: "The project's name: lowercase letters, digits, single hyphens", required: true, flag: false }, { name: "repo", summary: "The GitHub repository, as owner/name", required: true, flag: false }, { name: "root_directory", summary: "Where in the repository the project lives, such as web/site; empty for the repository's root", required: false, flag: false }, { name: "production_branch", summary: "The branch whose deploys go to production; every other branch deploys a preview [default: the repository's default branch, when Weft's GitHub App reads it, else main]", required: false, flag: false }, { name: "dockerfile_path", summary: "Relative Dockerfile path inside the project (such as ci_cd/Dockerfile), or `none` to skip root Dockerfile detection and use native framework detection; \"\" clears it", required: false, flag: false }, { name: "node_version", summary: "Node version for builds (20, 22.x, 22.14.0, lts/*); wins over engines.node, .nvmrc and .node-version. Omit or \"\" / auto for auto-detect (repo pin, else Node 22 LTS)", required: false, flag: false }] },
  "import.vercel": { id: "import.vercel", method: "POST", path: "/v1/import/vercel", does: "overwrites", summary: "Move a project from Vercel: its repository, root directory, build settings, variables and domains; what cannot carry over is named, and each domain's switch to Weft is walked", inputs: [{ name: "vercel_project", summary: "The Vercel project's name or id", required: true, flag: false }, { name: "vercel_token", summary: "A Vercel token that can read the project, used for this import and never kept", required: true, flag: false }, { name: "vercel_team", summary: "The Vercel team the project is under, if any", required: false, flag: false }, { name: "name", summary: "The Weft project to make or add to [default: Vercel's name]", required: false, flag: false }] },
  "projects.list": { id: "projects.list", method: "GET", path: "/v1/projects", does: "reads", summary: "List the team's projects", inputs: [] },
  "projects.get": { id: "projects.get", method: "GET", path: "/v1/projects/{name}", does: "reads", summary: "Show one project and its URL", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "projects.update": { id: "projects.update", method: "PUT", path: "/v1/projects/{name}", does: "overwrites", summary: "Change a project's settings: where it lives, its production branch, its memory and its build settings apply from its next deploy, when it freezes at once, whether auto-deploy and branch previews run, whether a Dockerfile runs as a worker only, and uptime alert prefs", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "root_directory", summary: "Where in the repository the project lives, such as web/site; empty for the repository's root", required: false, flag: false }, { name: "production_branch", summary: "The branch whose deploys go to production from the next deploy; every other branch deploys a preview", required: false, flag: false }, { name: "freeze_previews", summary: "When its previews freeze once nobody opens them: idle minutes (1 to 10080), never, or default (the platform's)", required: false, flag: false }, { name: "freeze_production", summary: "When production freezes once nobody opens it: idle minutes (1 to 10080), never, or default (never)", required: false, flag: false }, { name: "memory_production", summary: "How much memory each running instance of production gets, from its next deploy: whole megabytes (128 to 65536), or default (512). Next.js needs 256 or more", required: false, flag: false }, { name: "memory_previews", summary: "How much memory each running instance of a preview gets, from its next deploy: whole megabytes (128 to 65536), or default (256). Next.js needs 256 or more", required: false, flag: false }, { name: "install_command", summary: "The project's own install command, used where the repository's vercel.json sets none; \"\" clears it", required: false, flag: false }, { name: "build_command", summary: "The project's own build command, used where the repository's vercel.json sets none; \"\" clears it", required: false, flag: false }, { name: "output_directory", summary: "The project's own output directory, inside the project's, used where the repository's vercel.json sets none; \"\" clears it", required: false, flag: false }, { name: "dev_command", summary: "The project's own development command for weft dev, used where the repository's vercel.json sets none; \"\" clears it", required: false, flag: false }, { name: "dockerfile_path", summary: "Relative Dockerfile path inside the project (such as ci_cd/Dockerfile), or `none` to skip root Dockerfile detection and use native framework detection; \"\" clears it", required: false, flag: false }, { name: "node_version", summary: "Node version for builds (20, 22.x, 22.14.0, lts/*); wins over engines.node, .nvmrc and .node-version. Omit or \"\" / auto for auto-detect (repo pin, else Node 22 LTS)", required: false, flag: false }, { name: "branch_previews_enabled", summary: "Whether pushes and pull requests to non-production branches create preview deployments: on or off (default on). Production branch pushes always deploy", required: false, flag: false }, { name: "auto_deploy", summary: "Whether GitHub pushes create deployments: on or off (default on). Manual deploys still build when off", required: false, flag: false }, { name: "worker_only", summary: "Whether a Dockerfile project's one process is a background worker with no HTTP PORT: on or off (default off). Applies from the next deploy", required: false, flag: false }, { name: "uptime_alerts_enabled", summary: "Whether production down/up is mailed for this project: on or off (default on)", required: false, flag: false }, { name: "uptime_recovery_alerts", summary: "Whether recovery (back up) mails are sent after a mailed down: on or off (default on)", required: false, flag: false }, { name: "downtime_alert_delay_seconds", summary: "Continuous downtime before a production-down mail, in seconds; default clears the override", required: false, flag: false }, { name: "pause_alerts_during_deploy", summary: "Whether deploys pause uptime mail: on, off, or default (inherit the team)", required: false, flag: false }] },
  "projects.delete": { id: "projects.delete", method: "DELETE", path: "/v1/projects/{name}", does: "overwrites", summary: "Delete a project: its deployments, variables, domains and the rest go with it, its apps stop, and its servers get their memory back; a person or the operator only, never an agent token", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "projects.stop": { id: "projects.stop", method: "POST", path: "/v1/projects/{name}/stop", does: "overwrites", summary: "Stop a project: its production, previews, workers, crons and background jobs, until it is started again. Its variables, domains and deployments stay, and a push does not start it; a person or the operator only, never an agent token", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "projects.start": { id: "projects.start", method: "POST", path: "/v1/projects/{name}/start", does: "adds", summary: "Start a stopped project again as it was: nothing is built, and its production and previews run the deployments they had; a person or the operator only, never an agent token", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "deployments.create": { id: "deployments.create", method: "POST", path: "/v1/projects/{name}/deployments", does: "adds", summary: "Deploy a branch of a project; production's branch goes live when its build is ready, unless a newer deploy is live or production was rolled back", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "branch", summary: "The branch to deploy (default: the production branch)", required: false, flag: false }, { name: "commit", summary: "The commit to deploy, by its full id (default: the branch's latest)", required: false, flag: false }, { name: "upload", summary: "A folder uploaded with uploads.create, in place of a commit: what `weft deploy --folder` sends", required: false, flag: false }, { name: "dry_run", summary: "Say what would happen, and change nothing", required: false, flag: true }] },
  "deployments.list": { id: "deployments.list", method: "GET", path: "/v1/projects/{name}/deployments", does: "reads", summary: "List a project's deployments, newest first, with the one production serves", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "deployments.logs": { id: "deployments.logs", method: "GET", path: "/v1/projects/{name}/deployments/{id}/logs", does: "reads", summary: "Read what a deployment's build printed, with secrets redacted: the newest 2,000 lines of each of a project's 50 newest builds", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "id", summary: "The deployment's id", required: true, flag: false }, { name: "after", summary: "Only lines after this one (a `seq`, or `next` from the last read), to follow the build", required: false, flag: false }, { name: "lines", summary: "How many lines at most: the newest, or the first after `after` (default and at most 2000)", required: false, flag: false }] },
  "deployments.promote": { id: "deployments.promote", method: "POST", path: "/v1/projects/{name}/deployments/{id}/promote", does: "overwrites", summary: "Point production at a ready deployment: one of production's without rebuilding while its server has its build; a preview built again first, with production's variables and key", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "id", summary: "The deployment's id", required: true, flag: false }] },
  "projects.rollback": { id: "projects.rollback", method: "POST", path: "/v1/projects/{name}/rollback", does: "overwrites", summary: "Move production back to the deployment it served before, without rebuilding while its server has its build; it stays there until a deployment is promoted", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "previews.remove": { id: "previews.remove", method: "POST", path: "/v1/projects/{name}/previews/remove", does: "overwrites", summary: "Remove a branch's preview at once: its address stops answering and its app stops, until the branch is deployed again; what production serves or can be rolled back to stays", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "branch", summary: "The branch whose preview goes, never the production branch", required: true, flag: false }] },
  "env.list": { id: "env.list", method: "GET", path: "/v1/projects/{name}/env", does: "reads", summary: "List a project's environment variables and the environments each is set for, never their values", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "env.set": { id: "env.set", method: "PUT", path: "/v1/projects/{name}/env/{key}", does: "overwrites", summary: "Set an environment variable for production, previews or both, and deploy again what each runs", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "key", summary: "The variable's name: letters, digits and `_`, such as DATABASE_URL", required: true, flag: false }, { name: "value", summary: "The value, kept encrypted; empty, each environment named keeps the one it has", required: true, flag: false }, { name: "environments", summary: "production, preview, or both comma-separated (default: both)", required: false, flag: false }, { name: "only", summary: "Take the value away from every environment not named", required: false, flag: true }, { name: "dry_run", summary: "Say what would happen, and change nothing", required: false, flag: true }, { name: "no_redeploy", summary: "Change the variable only: what runs keeps its values until its next deploy", required: false, flag: true }] },
  "env.unset": { id: "env.unset", method: "DELETE", path: "/v1/projects/{name}/env/{key}", does: "overwrites", summary: "Remove an environment variable from every environment, and deploy again what each runs", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "key", summary: "The variable's name: letters, digits and `_`, such as DATABASE_URL", required: true, flag: false }, { name: "dry_run", summary: "Say what would happen, and change nothing", required: false, flag: true }, { name: "no_redeploy", summary: "Change the variable only: what runs keeps its values until its next deploy", required: false, flag: true }] },
  "env.pull": { id: "env.pull", method: "GET", path: "/v1/projects/{name}/env/values/{environment}", does: "hands_out", summary: "Show every environment variable's value in one environment, as a .env file", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "environment", summary: "production or preview", required: true, flag: false }] },
  "env.copy_from": { id: "env.copy_from", method: "POST", path: "/v1/projects/{name}/env/copy-from", does: "overwrites", summary: "Copy variables from another project on the same team, resealing server-side (never returns values)", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "from", summary: "The source project's name on this team", required: true, flag: false }, { name: "environment", summary: "production or preview: which environment to copy", required: true, flag: false }, { name: "keys", summary: "Names to copy, comma-separated; absent means every variable in that environment", required: false, flag: false }, { name: "overwrite", summary: "Replace names the target already has (default: false)", required: false, flag: true }, { name: "dry_run", summary: "Say what would happen, and change nothing", required: false, flag: true }, { name: "no_redeploy", summary: "Change the variable only: what runs keeps its values until its next deploy", required: false, flag: true }] },
  "env.export": { id: "env.export", method: "POST", path: "/v1/projects/{name}/env/export", does: "hands_out", summary: "Email an encrypted .env for one environment; the HTTP answer is only the one-time key (never values or the blob)", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "environment", summary: "production or preview", required: true, flag: false }] },
  "domains.add": { id: "domains.add", method: "POST", path: "/v1/projects/{name}/domains", does: "adds", summary: "Add a custom domain to a project: production answers on it once its DNS points at the server", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "domain", summary: "The domain, such as www.example.com", required: true, flag: false }] },
  "domains.list": { id: "domains.list", method: "GET", path: "/v1/projects/{name}/domains", does: "reads", summary: "List a project's custom domains", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "domains.remove": { id: "domains.remove", method: "DELETE", path: "/v1/projects/{name}/domains/{domain}", does: "overwrites", summary: "Remove a custom domain from a project; it stops answering", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "domain", summary: "The domain to remove", required: true, flag: false }] },
  "bypass.create": { id: "bypass.create", method: "POST", path: "/v1/projects/{name}/bypass-tokens", does: "opens", summary: "Make a token that opens a project's protected previews from CI, Playwright or an agent; shown once", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "scope", summary: "previews (the default), or previews-and-production", required: false, flag: false }] },
  "bypass.list": { id: "bypass.list", method: "GET", path: "/v1/projects/{name}/bypass-tokens", does: "reads", summary: "List a project's bypass tokens (their ids and scopes; tokens are never shown again)", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "bypass.revoke": { id: "bypass.revoke", method: "DELETE", path: "/v1/projects/{name}/bypass-tokens/{id}", does: "overwrites", summary: "Revoke a bypass token; routers refuse it from their next refresh", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "id", summary: "The token's id, from `weft bypass list`", required: true, flag: false }] },
  "logs.get": { id: "logs.get", method: "GET", path: "/v1/projects/{name}/logs", does: "reads", summary: "Read what a project's processes printed, every process in one stream, with secrets redacted", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "after", summary: "Only lines after this one (a `seq`, or `next` from the last read), to follow the stream", required: false, flag: false }, { name: "lines", summary: "How many lines at most (default 100, at most 1000)", required: false, flag: false }] },
  "logs.whole": { id: "logs.whole", method: "GET", path: "/v1/projects/{name}/logs/whole", does: "links", summary: "Read every line a project's processes printed that its servers still keep (14 days and 256 MB on each), with secrets redacted: a link to each server that routes one of its apps, read from that server's router, good for five minutes; `weft logs --whole` reads them all and merges their lines by time", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "runs.create": { id: "runs.create", method: "POST", path: "/v1/projects/{name}/runs", does: "overwrites", summary: "Run a shell command once against a deployment (a migration, a seed script), on the server that runs its app, in a copy of its build with its variables; then read what it prints and how it ended with `runs.get`", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "command", summary: "The shell command, as `sh -c` takes it, at most 4096 bytes", required: true, flag: false }, { name: "deployment", summary: "The deployment to run it against (its id) [default: production's]", required: false, flag: false }] },
  "runs.get": { id: "runs.get", method: "GET", path: "/v1/projects/{name}/runs/{id}", does: "reads", summary: "Read a run: how far it has got, its exit code once it ends, and what it printed, with secrets redacted", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "id", summary: "The run's id, from `runs.create`", required: true, flag: false }, { name: "after", summary: "Only lines after this one (a `seq`, or `next` from the last read), to follow the run", required: false, flag: false }] },
  "metrics.get": { id: "metrics.get", method: "GET", path: "/v1/projects/{name}/metrics", does: "reads", summary: "Read what a project's apps did by the minute: requests by how they were answered, p50 and p95 latency, bytes sent, CPU and memory, summed across its deployments and servers, kept for a day", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }, { name: "deployment", summary: "Only this deployment's minutes (its id)", required: false, flag: false }, { name: "minutes", summary: "How many minutes back, the one in progress included (default 60, at most 1440)", required: false, flag: false }] },
  "metrics.full": { id: "metrics.full", method: "GET", path: "/v1/projects/{name}/metrics/full", does: "links", summary: "Read a project's full metrics, which its servers keep for 14 days: requests, latency and bytes by the minute, the busiest routes and the slowest requests; a link to each server that routes one of its apps, read from that server's router (add `&minutes=N`, at most 20160), good for five minutes; `weft metrics --full` reads them all and adds them up", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "uptime.get": { id: "uptime.get", method: "GET", path: "/v1/projects/{name}/uptime", does: "reads", summary: "Read whether a project's production is up and since when, as Weft's checks from outside find it once a minute: the share of the last day's checks it answered, its outages of the last 30 days and the last hour's checks", inputs: [{ name: "name", summary: "The project's name", required: true, flag: false }] },
  "auth.whoami": { id: "auth.whoami", method: "GET", path: "/v1/me", does: "reads", summary: "Say who the API takes you to be: a member's GitHub login, or the operator's token", inputs: [] },
  "members.add": { id: "members.add", method: "POST", path: "/v1/members", does: "opens", summary: "Add someone to the team by GitHub login: they can sign in, use the API and open previews", inputs: [{ name: "login", summary: "A GitHub login, such as octocat", required: true, flag: false }] },
  "members.list": { id: "members.list", method: "GET", path: "/v1/members", does: "reads", summary: "List the team's members", inputs: [] },
  "members.remove": { id: "members.remove", method: "DELETE", path: "/v1/members/{login}", does: "overwrites", summary: "Remove someone from the team: their tokens and sessions stop on their next request", inputs: [{ name: "login", summary: "A GitHub login, such as octocat", required: true, flag: false }] },
  "servers.connect": { id: "servers.connect", method: "POST", path: "/v1/servers", does: "opens", summary: "Connect a server over SSH: Weft makes it a key of its own and says how to add it", inputs: [{ name: "host", summary: "The server's host name or IP address", required: true, flag: false }, { name: "user", summary: "The user to connect as [default: root]", required: false, flag: false }, { name: "port", summary: "The SSH port [default: 22]", required: false, flag: false }, { name: "keep_key", summary: "Weft keeps its SSH key to the server. Left out or false, Weft takes the key off again once the server's agent has called in after the install", required: false, flag: true }] },
  "servers.install_script": { id: "servers.install_script", method: "GET", path: "/v1/servers/{id}/install-script", does: "hands_out", summary: "The script that installs Weft on a connected server, to run there as root", inputs: [{ name: "id", summary: "The server's id, from `weft servers connect`", required: true, flag: false }] },
  "servers.install": { id: "servers.install", method: "POST", path: "/v1/servers/{id}/install", does: "adds", summary: "Install Weft on a connected server over SSH: check it first, then install the agent and router", inputs: [{ name: "id", summary: "The server's id, from `weft servers connect`", required: true, flag: false }, { name: "password", summary: "A one-time password for the user Weft connects as, to add Weft's key with and never kept: `--password` reads it from WEFT_SSH_PASSWORD or one piped line, never an argument", required: false, flag: false }, { name: "keep_key", summary: "Weft keeps its SSH key to the server from now on. Left out or false, the choice made earlier stands: `weft servers revoke-key` is the way to give a kept key up", required: false, flag: true }] },
  "servers.list": { id: "servers.list", method: "GET", path: "/v1/servers", does: "reads", summary: "List the servers whose agents have connected, and whether each is online", inputs: [] },
  "servers.diagnose": { id: "servers.diagnose", method: "GET", path: "/v1/servers/{id}/diagnose", does: "reads", summary: "Bundle what Weft knows of a server for support: its agent's health, the apps on it and what is moving, where the team's builds are kept, and the recent activity that names it; nothing secret", inputs: [{ name: "id", summary: "The server's id, from `weft servers list`", required: true, flag: false }] },
  "servers.remove": { id: "servers.remove", method: "POST", path: "/v1/servers/{id}/remove", does: "overwrites", summary: "Remove a server Weft did not make: refused while apps run on it or a marketplace service is on it; Weft takes itself off it over SSH, forgets its key and answers its agent no more", inputs: [{ name: "id", summary: "The server's id, from `weft servers list`", required: true, flag: false }] },
  "servers.drain": { id: "servers.drain", method: "POST", path: "/v1/servers/{id}/drain", does: "overwrites", summary: "Drain a server: it takes no new apps, and its apps move to the team's other servers one at a time, with no request failing; the marketplace services on it stay there and go on running; refused when an app was deployed from a folder and the team's bucket does not hold its build, when its next app fits on no other server, or when one is moving onto it", inputs: [{ name: "id", summary: "The server's id, from `weft servers list`", required: true, flag: false }] },
  "servers.undrain": { id: "servers.undrain", method: "POST", path: "/v1/servers/{id}/undrain", does: "adds", summary: "Stop draining a server: it takes apps again; the move under way off it goes on to its end, nothing more moves off it, and the apps already moved stay moved", inputs: [{ name: "id", summary: "The server's id, from `weft servers list`", required: true, flag: false }] },
  "servers.rotate_key": { id: "servers.rotate_key", method: "POST", path: "/v1/servers/{id}/rotate-key", does: "overwrites", summary: "Replace the SSH key Weft holds for a server: the new one goes on and is checked before the old one comes off, so Weft is never locked out; after a revoke, says how to add the new one by hand", inputs: [{ name: "id", summary: "The server's id, from `weft servers list`", required: true, flag: false }] },
  "servers.revoke_key": { id: "servers.revoke_key", method: "POST", path: "/v1/servers/{id}/revoke-key", does: "overwrites", summary: "Forget the SSH key Weft holds for a server and take it off the server; its agent carries on over its own connection, and a server Weft cannot reach has the key forgotten all the same", inputs: [{ name: "id", summary: "The server's id, from `weft servers list`", required: true, flag: false }] },
  "tokens.create": { id: "tokens.create", method: "POST", path: "/v1/tokens", does: "opens", summary: "Make a token for an agent that reaches one project's previews, or its production too, for some days; shown once", inputs: [{ name: "name", summary: "What the agent is called, such as claude", required: true, flag: false }, { name: "project", summary: "The one project it reaches", required: true, flag: false }, { name: "reach", summary: "previews (the default) or production", required: false, flag: false }, { name: "days", summary: "How many days it works for (default 30, at most 365)", required: false, flag: false }] },
  "tokens.list": { id: "tokens.list", method: "GET", path: "/v1/tokens", does: "reads", summary: "List the team's tokens: whose each is, what it reaches and when it stops, never the token", inputs: [] },
  "tokens.revoke": { id: "tokens.revoke", method: "DELETE", path: "/v1/tokens/{id}", does: "overwrites", summary: "Stop a token on its next request", inputs: [{ name: "id", summary: "The token's id, from `weft tokens list`", required: true, flag: false }] },
  "alerts.list": { id: "alerts.list", method: "GET", path: "/v1/alerts", does: "reads", summary: "List the addresses the team's alerts are mailed to, each confirmed or waiting for someone to open the link mailed to it", inputs: [] },
  "alerts.add": { id: "alerts.add", method: "POST", path: "/v1/alerts", does: "opens", summary: "Mail the team's alerts (a server offline or back, production down or back up, a Weft release that broke apps, the servers limit near, a takedown) to an address, once someone opens the link mailed to it and confirms", inputs: [{ name: "address", summary: "The email address, such as ops@example.com", required: true, flag: false }] },
  "alerts.remove": { id: "alerts.remove", method: "DELETE", path: "/v1/alerts/{address}", does: "overwrites", summary: "Stop mailing the team's alerts to an address, at once", inputs: [{ name: "address", summary: "The email address, from `weft alerts`", required: true, flag: false }] },
  "alerts.settings.get": { id: "alerts.settings.get", method: "GET", path: "/v1/alerts/settings", does: "reads", summary: "Show the team's defaults for production uptime mail: how long downtime waits before a mail, and whether deploys pause those mails", inputs: [] },
  "alerts.settings.update": { id: "alerts.settings.update", method: "PUT", path: "/v1/alerts/settings", does: "overwrites", summary: "Change the team's defaults for production uptime mail (projects may override each)", inputs: [{ name: "downtime_alert_delay_seconds", summary: "Continuous downtime before a production-down mail, in seconds (60–3600; default 300)", required: false, flag: false }, { name: "pause_alerts_during_deploy", summary: "Whether deploys and promotions pause uptime mail: on or off (default on)", required: false, flag: false }] },
  ...MARKETPLACE_OPERATIONS,
  ...WEBHOOK_OPERATIONS,
};
