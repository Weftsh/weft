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

/** `StoppedView`: that its team stopped a project, and whether anything of it may still run (decision 1829). */
export interface Stopped {
  readonly state: "stopping" | "stopped";
  readonly by: string;
  readonly at: number;
  /** The servers that have not said yet that nothing of it runs there, the longest silent first. */
  readonly waits_for: readonly {
    readonly server: string;
    /** When it last called; absent where that cannot be told. */
    readonly last_seen?: number;
  }[];
  /** The deployment under way that starts it once it is live. */
  readonly starts_with?: string;
  /** All of it in words: "shop was stopped by octocat 3 minutes ago, and nothing of it runs". */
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

/** `MemoryView`: how much memory each running instance of production, and of a preview, gets (decision 0257). */
export interface Memory {
  readonly previews: AppMemory;
  readonly production: AppMemory;
}

/** `AppMemoryView`: one environment's memory, in whole megabytes. */
export interface AppMemory {
  /** What the project says: megabytes, or `default` (512 for production, 256 for a preview). */
  readonly setting: string;
  readonly next_deploy_mb: number;
  /** What is set aside for it now; absent while no server has it. */
  readonly now_mb?: number;
  /** Its server, where that one's agent holds it to the default whatever `setting` says: update it, then deploy. */
  readonly older_agent?: string;
  /** What `older_agent` serves production with, where that is a server it is spread to and not its own. */
  readonly older_agent_mb?: number;
}

/** `Site`: what serves a deployment's web requests, as its build found it (decision 0080). */
export type Site =
  | { readonly kind: "files"; readonly directory?: string }
  | { readonly kind: "server"; readonly command: string; readonly framework?: string }
  | { readonly kind: "image"; readonly dockerfile: string }
  | { readonly kind: "output" };

/** `PreviewRemoved`: what removing a branch's preview did (decision 0258). */
export interface PreviewRemoved {
  readonly branch: string;
  /** The deployments it removed, newest first: none when the preview was removed already. */
  readonly removed: readonly string[];
  /** Those of them that stay for production, which serves them or can be rolled back to them. */
  readonly kept_for_production: readonly string[];
}
