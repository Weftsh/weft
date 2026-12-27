// What the API answers, typed by hand for what the dashboard reads (decision 0042: the features, which run
// against the real control plane, catch a type that drifts). Each mirrors a type in `crates/contracts`; an
// operation not listed in `Known` answers `unknown` until the dashboard reads it. Every time (`created_at`, `at`, ...) is
// milliseconds since the Unix epoch, as `Date.now()` is.

import type { AccessAnswers } from "./access-types.ts";
import type { AlertAddressAdded, AlertAddressRemoved, AlertAddressView, AlertSettingsView } from "./alert-types.ts";
import type { WebhookAnswers } from "./webhook-types.ts";
import type { AppKeyAnswers } from "./app-key-types.ts";
import type { BillingView, CheckoutLink, PortalLink } from "./billing-types.ts";
import type { ReferralView } from "./referral-types.ts";
import type { Domain, DomainTarget } from "./domain-types.ts";
import type { EnvChanged, EnvCopied, EnvExported, EnvVar } from "./env-types.ts";
import type { GitHubRepositories } from "./github-types.ts";
import type { Job, JobList } from "./job-types.ts";
import type { MetricsView, UptimeView } from "./metrics-types.ts";
import type { MarketplaceAnswers } from "./marketplace-types.ts";
import type { Network, NetworkDeleted, ProjectDeleted } from "./network-types.ts";
import type { Freeze, PreviewRemoved, ProjectBuild, Takedown } from "./project-types.ts";
import type { RouterLink } from "./router-link.ts";
import type {
  BucketKeyHeld,
  Cloud,
  CloudSizes,
  CloudServerMade,
  Edge,
  KeyRevoked,
  KeyRotated,
  Server,
  ServerConnected,
  ServerDiagnosis,
  ServerDrained,
  ServerInstalled,
  ServerUndrained,
} from "./server-types.ts";
import type { StoragePolicy, StorageStatus } from "./storage-types.ts";
import type { Timeline } from "./timeline-types.ts";
import type { OperationId } from "./operations.ts";

export type { Timeline, TimelineStep } from "./timeline-types.ts";
export type { Freeze, ProjectBuild, Takedown } from "./project-types.ts";
export type { BucketUnanswered, StoragePolicy, StorageStatus, StorageView } from "./storage-types.ts";

/** `ProjectView` */
export interface Project {
  readonly id: string;
  readonly name: string;
  readonly repo: string;
  readonly root_directory?: string;
  /** The branch whose deploys go to production (decision 0065). */
  readonly production_branch: string;
  /** Whether non-production branch pushes create preview deployments (default true). */
  readonly branch_previews_enabled?: boolean;
  /** Whether GitHub pushes create deployments (default true, decision 0200). */
  readonly auto_deploy?: boolean;
  /** Whether a Dockerfile deploy is a worker with no HTTP PORT (default false, decision 0206). */
  readonly worker_only?: boolean;
  /** Production down/up mailed (default true, decision 0197). */
  readonly uptime_alerts_enabled?: boolean;
  /** Recovery mail after a mailed down (default true). */
  readonly uptime_recovery_alerts?: boolean;
  /** Downtime delay override in seconds; absent = team default. */
  readonly downtime_alert_delay_seconds?: number;
  /** Deploy-pause override; absent = team default. */
  readonly pause_alerts_during_deploy?: boolean;
  /** Production's address; for a private project, where its networks reach it, `http://<project>.internal`. */
  readonly url: string;
  /** No public address (decision 0167): only the projects in its networks reach it, at `url`. */
  readonly private?: boolean;
  /** When its apps freeze once nobody opens them; absent from a control plane older than decision 0051. */
  readonly freeze?: Freeze;
  /** Its own build settings, each where it sets one (decision 0098); absent when it sets none. */
  readonly build?: ProjectBuild;
  readonly created_at: number;
  /** The deployment production serves, once one has been promoted. */
  readonly production?: Deployment;
  /** The newest deployment when production does not serve it: a build under way, one that failed, or a preview. */
  readonly newest?: Deployment;
  /** Why the project is taken down, while it is (decision 0089): its names are out of DNS and nothing serves it. */
  readonly taken_down?: Takedown;
}

/** `DeploymentStatus` */
export type DeploymentStatus = "building" | "ready" | "failed" | "skipped";

/** `Site`: what serves a deployment's web requests, as its build found it (decision 0080). */
export type Site =
  | { readonly kind: "files"; readonly directory?: string }
  | { readonly kind: "server"; readonly command: string; readonly framework?: string }
  | { readonly kind: "image"; readonly dockerfile: string }
  | { readonly kind: "output" };

/** `Running`: what a deployment runs, as its build found it (decision 0080). Empty lists are left out. */
export interface Running {
  readonly site: Site;
  /** A build output's functions, by path. */
  readonly functions?: readonly string[];
  readonly workers?: readonly { readonly name: string; readonly command: string }[];
  readonly crons?: readonly Cron[];
  /** The Node and package manager its build ran on, which its apps run on too (decision 0090); absent for an image. */
  readonly toolchain?: Toolchain;
  /** Nothing of it answers visitors: it runs only workers or crons, and its address answers 404 (decision 0206). */
  readonly no_site?: boolean;
}

/** `Cron`: a schedule, and a path it calls with GET or a command it runs in a copy of production's build (decision 0095). */
export type Cron =
  | { readonly path: string; readonly command?: never; readonly schedule: string }
  | { readonly command: string; readonly path?: never; readonly schedule: string };

/** `Toolchain`: a Node release and the package manager beside it, where none means npm, which comes with Node; and the
 * Bun release its app runs on beside a package manager that is not Bun (`vercel.json`'s `bunVersion`). */
export interface Toolchain {
  readonly node: string;
  readonly manager?: { readonly tool: "pnpm" | "yarn" | "yarn-berry" | "bun"; readonly version: string };
  readonly bun?: string;
}

/** `DiskWrites`: what an app wrote to its server's disk since its build was kept there (decision 0082). */
export interface DiskWrites {
  readonly files: number;
  readonly bytes: number;
  /** Where: each file's folder cut to two levels (`data/uploads/`), or a file at the app's root; five at most. */
  readonly places?: readonly string[];
}

/** `SmokeTest`: how a preview answered `GET /` once its server routed it (decision 0084). */
export interface SmokeTest {
  /** The status it answered with; absent when nothing answered. */
  readonly status?: number;
  readonly millis: number;
  /** Why nothing answered, or why there is no screenshot. */
  readonly note?: string;
  /** Its screenshot's name: served at the deployment's URL + `/_weft/screenshots/<name>.png`. */
  readonly screenshot?: string;
}

/** `DeploymentView` */
export interface Deployment {
  readonly id: string;
  readonly branch: string;
  /** On production's own build of a preview that was promoted (decision 0248): that preview. */
  readonly promoted_from?: string;
  readonly commit?: string;
  /** The commit's subject line (first line of its message), when known. */
  readonly commit_title?: string;
  /** The rest of the commit message after the subject, when there is one. */
  readonly commit_body?: string;
  readonly status: DeploymentStatus;
  readonly error?: string;
  /** What skipped it, when the project's own rules did (decision 0068). */
  readonly skipped?: string;
  readonly warnings?: readonly string[];
  /** What it runs, once its build is ready; absent for a build made before Weft kept it. */
  readonly running?: Running;
  /** How its preview answered its smoke test, once its server took one. */
  readonly smoke?: SmokeTest;
  /** Whether production serves it now. */
  readonly production: boolean;
  /** Its build is ready, and production moves to it by itself within moments. */
  readonly going_live?: boolean;
  readonly rolled_back?: boolean;
  readonly url: string;
  readonly created_at: number;
  /** When its preview was removed and by whom (decision 0258): `url` leads to it no more, unless it is production's. */
  readonly removed_at?: number;
  readonly removed_by?: string;
  /** When its preview goes, as its branch was deleted on GitHub: a push of the branch before then keeps it. */
  readonly goes_at?: number;
  readonly waits?: string;
  /** What its app wrote to its server's disk lately; absent when nothing, or no server said in ten minutes. */
  readonly disk_writes?: DiskWrites;
  /** What its app is doing, as the server serving it said in the last three minutes (decision 0097). */
  readonly app?: AppView;
  /** On production spread across the team's servers: its home first, then each spread (decision 0178). */
  readonly runs_on?: readonly RunsOn[];
  /** While production's server has no build of it: what it goes on serving, and why its last build failed (decision 0222). */
  readonly moving_over?: MovingOver;
  /** The same of each other server a spread production runs on that has no build of it either. */
  readonly also_moving_over?: readonly MovingOver[];
  /** In the answer to a promote or a rollback: production's server, which has yet to say it serves it (decision 0222). */
  readonly switching?: string;
  /** A live multi-step timeline of this deploy (decision 0224). */
  readonly timeline?: Timeline;
}

/** `MovingOverView`: what one of production's servers goes on serving until it has the build of the deployment
 * production points at, and why its last build of it failed (decision 0222). */
export interface MovingOver {
  readonly server: string;
  readonly serves?: string;
  readonly failed?: string;
}

/** `RunsOnView`: one of the servers a production spread across the team's servers runs on (decision 0178). */
export interface RunsOn {
  readonly server: string;
  /** `home` builds it and runs its crons, workers and jobs; a spread runs its web processes alone, and is `sending on`
   * while its names point at it but it runs none of this deployment yet, or `catching up` while it serves the one before. */
  readonly runs_as: "home" | "starting" | "serving" | "sending on" | "catching up" | "leaving";
}

/** `AppView`: what a deployment's app is doing, as the server serving it last said (decision 0097). */
export interface AppView {
  /** `idle`: nobody has opened it for a minute, and it freezes when its time is up; `frozen`: the next visit wakes it;
   * `failed`: its server stopped it, and `why` says why. */
  readonly state: "running" | "idle" | "frozen" | "waking" | "failed";
  readonly server: string;
  /** When someone last opened it, for an app that may freeze. */
  readonly last_visit?: number;
  /** How long it may go unvisited before it freezes; absent when it never freezes. */
  readonly freeze_after_seconds?: number;
  /** For an idle app, how long until it freezes. */
  readonly freezes_in_seconds?: number;
  /** For a failed app, why its server stopped it (decision 0185). */
  readonly why?: string;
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
  /** The team the request acts for. */
  readonly team?: string;
  /** True when this control plane bills each team for its plan (decision 0087). */
  readonly bills?: boolean;
  /** True when this control plane mails alerts (decision 0100). */
  readonly mails?: boolean;
  /** The domain its projects get their addresses under; absent from a control plane that does not say it yet. */
  readonly apps_domain?: string;
}

/** `MemberView` */
export interface Member {
  readonly login: string;
  readonly added_at: number;
  /** Who asked them onto the team, while they have not said yes: until then they are not on it. */
  readonly invited_by?: string;
}

/** `ActivityView` */
export interface Activity {
  readonly at: number;
  readonly by: string;
  readonly what: string;
  readonly why: string;
  readonly done: boolean;
}

/** `TokenView`: whose a token is, what it reaches and when it stops, never the token. An agent's has a `name`, a
 * `project`, a `reach` (`previews` or `production`) and an `expires_at`; a person's own (`weft login`) has none, and
 * one an MCP client holds has the `client`'s name, as it gave it. */
export interface Token {
  readonly id: string;
  readonly name?: string;
  readonly owner?: string;
  readonly project?: string;
  readonly reach?: string;
  readonly created_at: number;
  readonly expires_at?: number;
  readonly client?: string;
  /** What an MCP client was let do: `full`, all its person may, or `read`, to read alone. */
  readonly access?: string;
  /** The projects one that only reads may read, by their names now; absent when it reads every one. */
  readonly reads?: readonly string[];
}

/** `TokenCreated`: the token, this once, and what it is. */
export interface TokenMade extends Token {
  readonly token: string;
}

/** `ImportReport`: what an import from Vercel made or added to, and what it left behind with what to do instead. */
export interface ImportReport {
  readonly project: Project;
  /** False when the Weft project was there already, and the import added to it. */
  readonly created: boolean;
  readonly variables: readonly string[];
  readonly domains: readonly string[];
  /** The build settings made on Vercel's dashboard, carried over as the project's own (decision 0098). */
  readonly build?: ProjectBuild;
  readonly not_carried_over: readonly string[];
  /** Each domain the import added, with its record and where DNS points it now: the switch from Vercel (decision
   * 0098). Absent when it added none. */
  readonly switch?: readonly Domain[];
}

interface Known extends AccessAnswers, AppKeyAnswers, MarketplaceAnswers, WebhookAnswers {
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
  "env.copy_from": EnvCopied;
  "env.export": EnvExported;
  "domains.list": { readonly domains: readonly Domain[]; readonly target?: DomainTarget };
  "domains.add": Domain;
  "domains.remove": { readonly domain: string; readonly removed: boolean };
  "logs.get": LogView;
  "logs.whole": { readonly links: readonly RouterLink[] };
  "metrics.full": { readonly links: readonly RouterLink[] };
  "metrics.get": MetricsView;
  "uptime.get": UptimeView;
  "jobs.enqueue": Job;
  "jobs.list": JobList;
  "auth.whoami": WhoAmI;
  "members.list": { readonly members: readonly Member[] };
  "members.add": { readonly login: string; readonly added: boolean; readonly join_at?: string };
  "members.remove": { readonly login: string; readonly removed: boolean };
  "tokens.list": readonly Token[];
  "tokens.create": TokenMade;
  "tokens.revoke": { readonly id: string; readonly revoked: boolean };
  "alerts.list": readonly AlertAddressView[];
  "alerts.add": AlertAddressAdded;
  "alerts.remove": AlertAddressRemoved;
  "alerts.settings.get": AlertSettingsView;
  "alerts.settings.update": AlertSettingsView;
  "clouds.list": readonly Cloud[];
  "clouds.connect": Cloud;
  "clouds.scaling": Cloud;
  "clouds.limit": Cloud;
  "clouds.size": Cloud;
  "clouds.sizes": CloudSizes;
  "clouds.sizes_for_token": CloudSizes;
  "clouds.disconnect": { readonly provider: string };
  "edge.show": { readonly edge?: Edge };
  "edge.enable": Edge;
  "edge.disable": Edge;
  "servers.create": CloudServerMade;
  "servers.destroy": {
    readonly id: string;
    readonly provider: string;
    readonly repoint?: readonly Domain[];
    readonly bucket_key?: BucketKeyHeld;
  };
  "servers.remove": {
    readonly id: string;
    readonly taken_off: boolean;
    readonly left?: string;
    readonly repoint?: readonly Domain[];
    readonly bucket_key?: BucketKeyHeld;
  };
  "servers.drain": ServerDrained;
  "servers.undrain": ServerUndrained;
  "servers.rotate_key": KeyRotated;
  "servers.revoke_key": KeyRevoked;
  "activity.list": readonly Activity[];
  "servers.list": readonly Server[];
  "servers.diagnose": ServerDiagnosis;
  "servers.connect": ServerConnected;
  "servers.install_script": { readonly id: string; readonly script: string };
  "servers.install": ServerInstalled;
  "servers.label": Server;
  "import.vercel": ImportReport;
  "github.repositories": GitHubRepositories;
  "storage.show": StorageStatus;
  "storage.connect": StorageStatus;
  "storage.disconnect": StorageStatus;
  "storage.policy": StoragePolicy;
  "billing.show": BillingView;
  "billing.checkout": CheckoutLink;
  "billing.portal": PortalLink;
  "referrals.show": ReferralView;
  "referrals.copied": ReferralView;
  "networks.list": readonly Network[];
  "networks.show": Network;
  "networks.create": Network;
  "networks.delete": NetworkDeleted;
  "projects.delete": ProjectDeleted;
  "previews.remove": PreviewRemoved;
  "networks.add": Network;
  "networks.remove": Network;
  "networks.previews_reach_production": Network;
}

/** What each operation answers. */
export type Outputs = { readonly [Id in OperationId]: Id extends keyof Known ? Known[Id] : unknown };
