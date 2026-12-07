// A project's environment variables on the wire, typed by hand as `types.ts` is: names and where each applies, never
// a value but in `env pull`; and what a set or unset did, with the deploys it started (decision 0109).

/** `EnvVarView`: a variable's name and where it applies, never its value. */
export interface EnvVar {
  readonly name: string;
  readonly environments: readonly string[];
  readonly updated_at: number;
}

/** `RedeployView`: a deploy a variable change started, an environment built again at the commit it runs. */
export interface Redeploy {
  readonly environment: "production" | "preview";
  readonly branch: string;
  readonly commit: string;
  /** Left out in a dry run. */
  readonly deployment?: string;
  readonly url: string;
}

/** `EnvChanged`: what a set or unset did, and what it deployed again to take effect (decision 0109). */
export interface EnvChanged {
  readonly name: string;
  readonly environments: readonly string[];
  readonly replaced?: readonly string[];
  readonly removed?: boolean;
  readonly dry_run?: boolean;
  readonly redeploys?: readonly Redeploy[];
  /** What still runs on the old values, each with why and what to do. */
  readonly kept?: readonly string[];
}
