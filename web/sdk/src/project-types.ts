// Project-shaped answers on the wire (decision 0042): kept apart from `types.ts` so each file stays under the line limit.

/** A project's own build settings: used where the repository's configuration leaves the same setting unset. */
export interface ProjectBuild {
  readonly install_command?: string;
  readonly build_command?: string;
  readonly output_directory?: string;
  readonly dev_command?: string;
  readonly dockerfile_path?: string;
  /** Node version override (`20`, `22.x`, …); wins over repo pins. Absent: auto-detect (repo pin, else Node 22 LTS). */
  readonly node_version?: string;
}

/** `TakedownView`: who took a project down (`operator`, or `check` for the reputation check), why and when. */
export interface Takedown {
  readonly project: string;
  readonly team: string;
  readonly by: "operator" | "check";
  readonly reason: string;
  readonly at: number;
  /** All of it in words, as the team is shown it: "taken down by this control plane's operator: ...". */
  readonly said: string;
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

/** `PreviewRemoved`: what removing a branch's preview did (decision 0258). */
export interface PreviewRemoved {
  readonly branch: string;
  /** The deployments it removed, newest first: none when the preview was removed already. */
  readonly removed: readonly string[];
  /** Those of them that stay for production, which serves them or can be rolled back to them. */
  readonly kept_for_production: readonly string[];
}
