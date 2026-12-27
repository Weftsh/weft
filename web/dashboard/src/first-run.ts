// First-run guidance on the Projects page: which step is next, what is worth doing once an app is live, and whether a
// checklist was dismissed for this team.

import type { Project, Server, WhoAmI } from "@weft/sdk";

import { projectHref, teamHref } from "./links.ts";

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

const isLive = (project: Project) => Boolean(project.production) && !project.taken_down;

/** Where a team is, by its projects and, once they have answered, its servers. */
export function firstRunOf(servers: readonly Server[] | undefined, projects: readonly Project[]): FirstRunState {
  const hasProject = projects.length > 0;
  const live = projects.some(isLive);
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

/** A line of "Worth doing next": its words, and the place it is done. */
export interface WorthDoing {
  readonly title: string;
  readonly href: string;
}

/** Whether visitors reach it at a domain of the team's own. Not known without `appsDomain`, which Weft's own are under. */
function atOwnDomain({ private: hidden, url }: Project, appsDomain: string | undefined): boolean {
  if (hidden || !appsDomain) return false;
  const host = new URL(url).hostname;
  return host !== appsDomain && !host.endsWith(`.${appsDomain}`);
}

/** Whether anything of it answers visitors. One that runs only workers or crons is live, but its address answers 404 and
 * it never freezes (decision 0206). */
const answersVisitors = ({ worker_only, production }: Project) => !worker_only && !production?.running?.no_site;

/** Whether its production ever freezes: the router freezes only what has a web process, which static files have none of
 * but for the functions beside them. One that does not say what it runs counts as having one. */
function freezes({ production }: Project): boolean {
  const running = production?.running;
  if (running?.site.kind !== "files" && running?.site.kind !== "output") return true;
  return Boolean(running.functions?.length);
}

/** What a team with a live project has not done yet, as far as its projects tell: each where the first of them it can be
 * done for does it, and none it can be done for leaves it out. Who is on the team is not among them, so inviting
 * somebody stays. */
export function worthDoing(projects: readonly Project[], appsDomain: string | undefined): readonly WorthDoing[] {
  const serving = projects.filter((project) => isLive(project) && answersVisitors(project));
  const open = serving.find((project) => !project.private);
  const idle = serving.find(freezes);
  const items: WorthDoing[] = [];
  if (open && !projects.some((project) => atOwnDomain(project, appsDomain))) {
    items.push({ title: "Add a custom domain", href: projectHref(open.name, "domains") });
  }
  if (idle && !projects.some(({ freeze }) => freeze?.production_after_minutes !== undefined)) {
    items.push({ title: "Freeze production when idle", href: projectHref(idle.name, "settings") });
  }
  items.push({ title: "Invite a teammate", href: teamHref("members") });
  return items;
}
