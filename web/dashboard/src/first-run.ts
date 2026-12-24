// First-run guidance on the Projects page: which step is next, and whether a checklist was dismissed for this team.

import type { Project, Server, WhoAmI } from "@weft/sdk";

export type FirstRunStep = "server" | "repo" | "deploy" | "live";

export interface FirstRunState {
  /** Nothing until the servers have answered: which step is next is not known without them. */
  readonly step?: FirstRunStep;
  /** True once production answers somewhere. */
  readonly live: boolean;
  /** Nothing until the servers have answered. */
  readonly hasServer?: boolean;
  readonly hasProject: boolean;
}

const SKIP_PREFIX = "weft:first-run:skip:";
const NEXT_PREFIX = "weft:worth-next:dismiss:";

function key(prefix: string, me: WhoAmI): string {
  // One team per signed-in browser session in practice; login scopes the dismissal so two people on one machine
  // do not share it.
  return `${prefix}${me.login ?? "team"}`;
}

/** Where a team is, by its projects and, once they have answered, its servers. */
export function firstRunOf(servers: readonly Server[] | undefined, projects: readonly Project[]): FirstRunState {
  const hasProject = projects.length > 0;
  const live = projects.some((project) => Boolean(project.production) && !project.taken_down);
  if (!servers) return { live, hasProject };
  const hasServer = servers.length > 0;
  if (!hasServer) return { step: "server", live, hasServer, hasProject };
  if (!hasProject) return { step: "repo", live, hasServer, hasProject };
  if (!live) return { step: "deploy", live, hasServer, hasProject };
  return { step: "live", live, hasServer, hasProject };
}

/** Show the guided "Get your first app live" card until skipped or the team is live. */
export function showFirstRun(state: FirstRunState, me: WhoAmI, storage: Storage | undefined): boolean {
  if (state.live) return false;
  if (!storage) return true;
  return storage.getItem(key(SKIP_PREFIX, me)) !== "1";
}

export function skipFirstRun(me: WhoAmI, storage: Storage | undefined): void {
  storage?.setItem(key(SKIP_PREFIX, me), "1");
}

/** After the first live project: a calm "Worth doing next" until dismissed. */
export function showWorthNext(state: FirstRunState, me: WhoAmI, storage: Storage | undefined): boolean {
  if (!state.live) return false;
  if (!storage) return true;
  return storage.getItem(key(NEXT_PREFIX, me)) !== "1";
}

export function dismissWorthNext(me: WhoAmI, storage: Storage | undefined): void {
  storage?.setItem(key(NEXT_PREFIX, me), "1");
}

export function browserStorage(): Storage | undefined {
  if (typeof window === "undefined") return undefined;
  try {
    return window.localStorage;
  } catch {
    return undefined;
  }
}
