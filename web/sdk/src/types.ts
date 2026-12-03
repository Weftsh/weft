// What the API answers, typed by hand for what the dashboard reads (decision 0042: the features, which run
// against the real control plane, catch a type that drifts). Each mirrors a type in `crates/contracts`; an
// operation not listed in `Known` answers `unknown` until the dashboard reads it. Every time (`created_at`, `at`, ...) is
// milliseconds since the Unix epoch, as `Date.now()` is.

import type { OperationId } from "./operations.ts";

/** `ProjectView` */
export interface Project {
  readonly id: string;
  readonly name: string;
  readonly repo: string;
  readonly root_directory?: string;
  /** Production's address. */
  readonly url: string;
  readonly created_at: number;
}

/** `DeploymentStatus` */
export type DeploymentStatus = "building" | "ready" | "failed";

/** `DeploymentView` */
export interface Deployment {
  readonly id: string;
  readonly branch: string;
  readonly commit?: string;
  readonly status: DeploymentStatus;
  readonly error?: string;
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

/** `DomainView` */
export interface Domain {
  readonly domain: string;
  readonly url: string;
}

/** `LogLineView` */
export interface LogLine {
  readonly seq: number;
  readonly revision: string;
  readonly process: string;
  readonly at: number;
  readonly text: string;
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

interface Known {
  "projects.list": readonly Project[];
  "projects.get": Project;
  "projects.create": Project;
  "deployments.list": readonly Deployment[];
  "deployments.create": Deployment;
  "deployments.promote": Deployment;
  "projects.rollback": Deployment;
  "env.list": { readonly variables: readonly EnvVar[] };
  "env.set": EnvChanged;
  "env.unset": EnvChanged;
  "domains.list": { readonly domains: readonly Domain[] };
  "domains.add": Domain;
  "domains.remove": { readonly domain: string; readonly removed: boolean };
  "logs.get": { readonly lines: readonly LogLine[]; readonly next: number };
  "auth.whoami": WhoAmI;
  "members.list": { readonly members: readonly Member[] };
  "activity.list": readonly Activity[];
}

/** What each operation answers. */
export type Outputs = { readonly [Id in OperationId]: Id extends keyof Known ? Known[Id] : unknown };
