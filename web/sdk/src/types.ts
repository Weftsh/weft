// What the API answers, typed by hand for what the dashboard reads (decision 0042: the features, which run
// against the real control plane, catch a type that drifts). Each mirrors a type in `crates/contracts`; an
// operation not listed in `Known` answers `unknown` until the dashboard reads it. Every time (`created_at`, `at`, ...) is
// milliseconds since the Unix epoch, as `Date.now()` is.

import type { Access, BypassMade, BypassToken, Firewall, ShareLinkMade } from "./access-types.ts";
import type { Job, JobList } from "./job-types.ts";
import type { OperationId } from "./operations.ts";

/** `ProjectView` */
export interface Project {
  readonly id: string;
  readonly name: string;
  readonly repo: string;
  readonly root_directory?: string;
  /** The branch whose deploys go to production (decision 0065). */
  readonly production_branch: string;
  /** Production's address. */
  readonly url: string;
  /** When its apps freeze once nobody opens them; absent from a control plane older than decision 0051. */
  readonly freeze?: Freeze;
  readonly created_at: number;
  /** The deployment production serves, once one has been promoted. */
  readonly production?: Deployment;
  /** The newest deployment when production does not serve it: a build under way, one that failed, or a preview. */
  readonly newest?: Deployment;
}

/** `FreezeView`: each environment's setting (idle minutes, `never` or `default`), and what it comes to here. */
export interface Freeze {
  readonly previews: string;
  readonly production: string;
  /** In idle minutes; absent when previews stay on. */
  readonly previews_after_minutes?: number;
  /** In idle minutes; absent when production stays on. */
  readonly production_after_minutes?: number;
  /** What `default` comes to for previews on this platform; absent when they stay on. Production's is always on. */
  readonly default_previews_after_minutes?: number;
}

/** `DeploymentStatus` */
export type DeploymentStatus = "building" | "ready" | "failed" | "skipped";

/** `DeploymentView` */
export interface Deployment {
  readonly id: string;
  readonly branch: string;
  readonly commit?: string;
  readonly status: DeploymentStatus;
  readonly error?: string;
  /** What skipped it, when the project's own rules did (decision 0068). */
  readonly skipped?: string;
  readonly warnings?: readonly string[];
  /** Whether production serves it now. */
  readonly production: boolean;
  readonly rolled_back?: boolean;
  readonly url: string;
  readonly created_at: number;
  readonly waits?: string;
}

/** `EnvVarView`: a variable's name and where it applies, never its value. */
export interface EnvVar {
  readonly name: string;
  readonly environments: readonly string[];
  readonly updated_at: number;
}

/** `EnvChanged` */
export interface EnvChanged {
  readonly name: string;
  readonly environments: readonly string[];
  readonly replaced?: readonly string[];
  readonly removed?: boolean;
  readonly dry_run?: boolean;
}

/** `DomainRecord`: one record to make at the DNS provider of a custom domain's zone (decision 0064). */
export interface DomainRecord {
  readonly type: "CNAME" | "A" | "AAAA";
  /** Its name in its zone: `www`, or `@` for the zone itself. */
  readonly name: string;
  readonly zone: string;
  readonly value: string;
}

/** `DomainView` */
export interface Domain {
  readonly domain: string;
  readonly url: string;
  /** Left out while the domain needs an address and production runs on no server yet. */
  readonly records?: readonly DomainRecord[];
}

/** `LogLineView` */
export interface LogLine {
  readonly seq: number;
  readonly revision: string;
  readonly process: string;
  readonly at: number;
  readonly text: string;
}

/** `LogView`: lines in the order they were printed, and `next`, to pass as `after` to read what comes after them. */
export interface LogView {
  readonly lines: readonly LogLine[];
  readonly next: number;
}

/** `WhoAmI` */
export interface WhoAmI {
  readonly login?: string;
  readonly operator: boolean;
}

/** `MemberView` */
export interface Member {
  readonly login: string;
  readonly added_at: number;
}

/** `ActivityView` */
export interface Activity {
  readonly at: number;
  readonly by: string;
  readonly what: string;
  readonly why: string;
  readonly done: boolean;
}

/** `ServerView`: `status` is `online`, `offline`, `not installed`, `provisioning`, `draining` or `removed`. */
export interface Server {
  readonly id: string;
  /** `-` until its agent has called. */
  readonly agent_version: string;
  readonly status: string;
  readonly host?: string;
  readonly first_seen: number;
  readonly last_seen: number;
  readonly memory_mb?: number;
  /** Its public address, as its agent last said: where DNS points the names of its apps. */
  readonly address?: string;
  readonly reserved_mb: number;
  /** Left out when there are none, as `labels` is. */
  readonly apps?: readonly string[];
  /** `prod`, `preview`, `build`; left out until its agent has called. */
  readonly labels?: readonly string[];
  /** For a server connected over SSH and not installed yet: the command that adds Weft's key to it. */
  readonly add_key?: string;
  /** For a server connected over SSH: whether Weft holds a key for it (decision 0070). Absent for one made in a cloud. */
  readonly ssh_key?: "held" | "revoked";
}

/** `KeyRotated`: Weft holds a new key, and the server lets it in. */
export interface KeyRotated {
  readonly id: string;
  readonly public_key: string;
  /** When Weft held no key to put the new one on with: the command that adds it, to run by hand. */
  readonly add_key?: string;
  /** When the old key could not be taken off: why, then on its own line the key to remove by hand. */
  readonly left?: string;
}

/** `KeyRevoked`: Weft holds no key for the server now. */
export interface KeyRevoked {
  readonly id: string;
  readonly taken_off: boolean;
  /** When the key could not be taken off: why, then on its own line the key to remove by hand. */
  readonly left?: string;
}

/** `ServerConnected` */
export interface ServerConnected {
  readonly id: string;
  /** `user@host:port` */
  readonly ssh: string;
  readonly public_key: string;
  readonly add_key: string;
  readonly install: string;
}

/** `ServerInstalled` */
export interface ServerInstalled {
  readonly id: string;
  readonly system: string;
  readonly arch: string;
  readonly warnings?: readonly string[];
  readonly log: string;
}

/** `TokenView`: whose a token is, what it reaches and when it stops, never the token. An agent's has a `name`, a
 * `project`, a `reach` (`previews` or `production`) and an `expires_at`; a person's own (`weft login`) has none. */
export interface Token {
  readonly id: string;
  readonly name?: string;
  readonly owner?: string;
  readonly project?: string;
  readonly reach?: string;
  readonly created_at: number;
  readonly expires_at?: number;
}

/** `TokenCreated`: the token, this once, and what it is. */
export interface TokenMade extends Token {
  readonly token: string;
}

/** `CloudView`: a connected cloud account, never its token. `scaling` is `on`, `dry-run` or `off`. */
export interface Cloud {
  readonly provider: string;
  readonly region: string;
  readonly max_servers: number;
  readonly servers: readonly string[];
  readonly scaling: string;
}

/** `CloudServerCreated`: a server made in a connected account; it installs Weft as it first boots. */
export interface CloudServerMade {
  readonly id: string;
  readonly provider: string;
  readonly region: string;
  readonly machine: string;
  readonly ipv4?: string;
}

/** `ImportReport`: what an import from Vercel made or added to, and what it left behind with what to do instead. */
export interface ImportReport {
  readonly project: Project;
  /** False when the Weft project was there already, and the import added to it. */
  readonly created: boolean;
  readonly variables: readonly string[];
  readonly domains: readonly string[];
  readonly not_carried_over: readonly string[];
}

/** `GitHubRepositories`: what Weft's GitHub App reads for the team, and where to install it on more. */
export interface GitHubRepositories {
  readonly install_url: string;
  readonly repositories: readonly { readonly repo: string; readonly private: boolean }[];
}

/** `StorageView`: the team's bucket, never its secret. An empty `prefix` is the whole bucket. */
export interface StorageView {
  readonly endpoint: string;
  readonly region: string;
  readonly bucket: string;
  readonly prefix: string;
  readonly access_key_id: string;
  readonly connected_at: number;
}

/** `StorageStatus`: the team's bucket, or none (each server keeps its builds on its own disk). */
export interface StorageStatus {
  readonly bucket: StorageView | null;
}

/** `StoragePolicy`: the least-privilege IAM policy for the bucket's key, and the same key on other providers. */
export interface StoragePolicy {
  readonly bucket: string;
  readonly prefix: string;
  readonly iam: string;
  readonly elsewhere: readonly string[];
}

/** `MinuteView`: one minute of a project, summed across its deployments and servers (decision 0054). */
export interface MinuteView {
  /** When it began. */
  readonly at: number;
  readonly requests: number;
  /** Answered 1xx or 2xx. */
  readonly ok: number;
  readonly redirects: number;
  readonly client_errors: number;
  readonly server_errors: number;
  /** Half the answers' heads were ready within this many microseconds. */
  readonly p50_us: number;
  /** 95 in 100 were ready within this many. */
  readonly p95_us: number;
  readonly bytes_out: number;
  /** CPU time the apps used, in milliseconds; absent where the runtime cannot tell. */
  readonly cpu_ms?: number;
  /** The most memory they held at once, in megabytes; absent where the runtime cannot tell. */
  readonly memory_mb?: number;
}

/** `MetricsView`: the minutes something was counted in, oldest first. */
export interface MetricsView {
  readonly minutes: readonly MinuteView[];
}

/** `CheckView`: one check of production from outside (decision 0055). */
export interface UptimeCheck {
  /** When it was made, in milliseconds since the Unix epoch. */
  readonly at: number;
  /** Whether it found production up: an answer under 500. */
  readonly up: boolean;
  /** The answer's status; absent if no answer came. */
  readonly status?: number;
  /** Why no answer came; absent if one did. */
  readonly why?: string;
  readonly took_ms: number;
}

/** `OutageView`: a time production was down. */
export interface Outage {
  /** The first of the failed checks that made it down. */
  readonly started: number;
  /** The check that found it up again; absent while it lasts. */
  readonly ended?: number;
  /** What the check that made it down found: a status, or why no answer came. */
  readonly reason: string;
}

/** `UptimeView`: whether production is up and since when, as Weft's checks once a minute find it. */
export interface UptimeView {
  /** Where production is checked; absent while there is no production. */
  readonly url?: string;
  /** Absent before the first check. */
  readonly status?: "up" | "down";
  readonly since?: number;
  /** How many of the last 24 hours' checks found it up, of how many. */
  readonly answered: number;
  readonly checked: number;
  /** The last hour's checks, oldest first. */
  readonly checks: readonly UptimeCheck[];
  /** The last 30 days' outages, oldest first; the last may still be going on. */
  readonly outages: readonly Outage[];
}

interface Known {
  "projects.list": readonly Project[];
  "projects.get": Project;
  "projects.create": Project;
  "projects.update": Project;
  "deployments.list": readonly Deployment[];
  "deployments.create": Deployment;
  "deployments.logs": LogView;
  "deployments.promote": Deployment;
  "projects.rollback": Deployment;
  "env.list": { readonly variables: readonly EnvVar[] };
  "env.set": EnvChanged;
  "env.unset": EnvChanged;
  "domains.list": { readonly domains: readonly Domain[] };
  "domains.add": Domain;
  "domains.remove": { readonly domain: string; readonly removed: boolean };
  "logs.get": LogView;
  "metrics.get": MetricsView;
  "uptime.get": UptimeView;
  "jobs.enqueue": Job;
  "jobs.list": JobList;
  "auth.whoami": WhoAmI;
  "members.list": { readonly members: readonly Member[] };
  "members.add": { readonly login: string; readonly added: boolean };
  "members.remove": { readonly login: string; readonly removed: boolean };
  "tokens.list": readonly Token[];
  "tokens.create": TokenMade;
  "tokens.revoke": { readonly id: string; readonly revoked: boolean };
  "clouds.list": readonly Cloud[];
  "clouds.connect": Cloud;
  "clouds.scaling": Cloud;
  "clouds.disconnect": { readonly provider: string };
  "servers.create": CloudServerMade;
  "servers.destroy": { readonly id: string; readonly provider: string };
  "servers.remove": { readonly id: string; readonly taken_off: boolean; readonly left?: string };
  "servers.rotate_key": KeyRotated;
  "servers.revoke_key": KeyRevoked;
  "activity.list": readonly Activity[];
  "servers.list": readonly Server[];
  "servers.connect": ServerConnected;
  "servers.install_script": { readonly id: string; readonly script: string };
  "servers.install": ServerInstalled;
  "servers.label": Server;
  "access.show": Access;
  "access.allow": Access;
  "access.deny": Access;
  "access.protect_production": Access;
  "firewall.show": Firewall;
  "firewall.block": Firewall;
  "firewall.allow": Firewall;
  "firewall.remove": Firewall;
  "firewall.limit": Firewall;
  "share.create": ShareLinkMade;
  "bypass.list": { readonly tokens: readonly BypassToken[] };
  "bypass.create": BypassMade;
  "bypass.revoke": { readonly id: string; readonly revoked: boolean };
  "import.vercel": ImportReport;
  "github.repositories": GitHubRepositories;
  "storage.show": StorageStatus;
  "storage.connect": StorageStatus;
  "storage.disconnect": StorageStatus;
  "storage.policy": StoragePolicy;
}

/** What each operation answers. */
export type Outputs = { readonly [Id in OperationId]: Id extends keyof Known ? Known[Id] : unknown };
