// A project's environment variables on the wire, typed by hand as `types.ts` is: names and where each applies, never
// a value but in `env pull`; what a set, unset or copy did, with the deploys it started (decision 0109); and what
// encrypted export answered — key and decrypt command only, never the blob (decision 0200).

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
  /** Of those set, the ones that keep the value they had. */
  readonly unchanged?: readonly string[];
  /** The environments whose value was taken away, as the change was for the others only. */
  readonly removed_from?: readonly string[];
  readonly removed?: boolean;
  readonly dry_run?: boolean;
  readonly redeploys?: readonly Redeploy[];
  /** What still runs on the old values, each with why and what to do. */
  readonly kept?: readonly string[];
}

/** `EnvCopied`: names copied from another project; never values. */
export interface EnvCopied {
  readonly from: string;
  readonly environment: string;
  readonly copied?: readonly string[];
  readonly overwritten?: readonly string[];
  readonly skipped?: readonly string[];
  readonly dry_run?: boolean;
  readonly redeploys?: readonly Redeploy[];
  readonly kept?: readonly string[];
}

/** `EnvExported`: one-time key and where the ciphertext was mailed — never values or the blob. */
export interface EnvExported {
  readonly key: string;
  readonly decrypt_command: string;
  readonly sent_to_masked_email: string;
  readonly variable_count: number;
  readonly filename: string;
}
