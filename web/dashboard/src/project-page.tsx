"use client";

// A project's page: its name, repository and production address, with whether production is up, and a tab for each
// thing a member drives (deployments, variables, domains, logs, metrics, access, settings), and its background jobs
// once it has queued one. Which project and tab are in the query string. Deployments, the tab most visits are for, comes with the page; every other tab's code loads
// when it is opened, so the page stays within its JavaScript budget however many tabs there are (decision 0042).

import type { Project } from "@weft/sdk";
import { Badge, Notice, TabLinks } from "@weft/ui";

import { mends } from "./api-error.ts";
import { inDemo, leftOut } from "./demo.ts";
import { Deployments } from "./deployments.tsx";
import { projectHref, TABS, type Tab } from "./links.ts";
import { LiveUrl } from "./live-url.tsx";
import type { Period } from "./metrics-periods.ts";
import { NotRead, Old, useUnanswered } from "./old-answer.tsx";
import { PrivateAddress } from "./private-address.tsx";
import { Shell } from "./session.tsx";
import { stopMovesOn } from "./stop-moves-on.ts";
import {
  Access,
  DemoPart,
  Domains,
  Jobs,
  Logs,
  Metrics,
  Settings,
  StoppedNotice,
  Uptime,
  Variables,
} from "./tab-code.ts";
import { useAsked } from "./use-asked.ts";
import { useOperation } from "./use-operation.ts";

/** Which code it is, and where production serves it: an address only once one does, and while it is not stopped. */
function Facts({ project }: { project: Project }) {
  return (
    <>
      <span className="min-w-0 break-all">
        {project.repo}
        {project.root_directory ? ` · ${project.root_directory}` : ""}
      </span>
      {project.auto_deploy === false ? (
        <span title="GitHub pushes do not deploy; deploy a branch or commit by hand">
          <Badge tone="neutral">Auto-deploy off</Badge>
        </span>
      ) : null}
      {project.taken_down || project.stopped ? null : project.production && project.private ? (
        // Nothing checks a private project from outside, where it has no address (decision 0167).
        <PrivateAddress url={project.url} />
      ) : project.production ? (
        <span className="flex min-w-0 flex-wrap items-center gap-2">
          <LiveUrl url={project.url} label="production" />
          <Uptime name={project.name} />
        </span>
      ) : (
        <span>Not in production yet</span>
      )}
    </>
  );
}

/** The name is the address's, so it is there before the project is; the line under it keeps one line's room till then. */
function Header({ name, project }: { name: string; project: Project | undefined }) {
  return (
    <div className="grid min-w-0 gap-1 overflow-hidden">
      <a href="/" className="py-0.5 text-sm text-muted-foreground hover:text-foreground">
        ← Projects
      </a>
      <h1 className="min-w-0 break-all font-mono text-2xl font-semibold tracking-tight">{name}</h1>
      <p className={`flex min-w-0 flex-wrap gap-x-3 gap-y-1 text-sm text-muted-foreground ${project ? "" : "h-8"}`}>
        {project ? <Facts project={project} /> : null}
      </p>
    </div>
  );
}

/** The open tab, which needs the project. */
function Tabbed({ project, tab, period, reload }: { project: Project; tab: Tab; period: Period; reload: () => void }) {
  if (inDemo() && leftOut(tab)) return <DemoPart part={tab} />;
  switch (tab) {
    case "deployments":
      return <Deployments project={project} onProductionMoved={reload} />;
    case "variables":
      return <Variables project={project} />;
    case "domains":
      return <Domains project={project} />;
    case "logs":
      return <Logs project={project} />;
    case "metrics":
      return <Metrics project={project} period={period} />;
    case "jobs":
      return <Jobs project={project} />;
    case "access":
      return <Access project={project} onChanged={reload} />;
    case "settings":
      return <Settings project={project} onChanged={reload} />;
  }
}

/** The least room the open tab has, the same at every step of its coming (the project, the tab's code, its answers): on
 * a phone the page's foot is then just below what the screen shows (more than 16rem stands above the tab), so no step
 * draws it in sight for the next to push far down. */
const TAB_ROOM = "min-h-[calc(100dvh-16rem)] sm:min-h-96";

/** How long until the project is read again: soon while it is stopping or a deploy is to start it, and once a minute
 * while it is stopped, as the notice says how long ago that was. */
const untilNext = (project: Project | undefined) =>
  project?.stopped ? (stopMovesOn(project) ? 3000 : 60_000) : undefined;

function Opened({ name, tab, period }: { name: string; tab: Tab; period: Period }) {
  const read = useOperation("projects.get", { name }, untilNext);
  const { reload } = read;
  const going = useUnanswered(read);
  // One that is read again by itself stays on the page when one of those reads fails: the next may not.
  const goesOn = read.error && mends(read.error) && untilNext(read.last?.data) !== undefined;
  const project = goesOn ? read.last?.data : read.data;
  // The Jobs tab only once there is a job to show; the tab reads the same answer, so this costs no second read.
  const hasJobs = (useOperation("jobs.list", { name }, undefined, { drawn: false }).data?.jobs.length ?? 0) > 0;
  if (read.error && !goesOn) return <NotRead read={read} what={name} />;
  const tabs = TABS.filter((t) => t.id !== "jobs" || tab === "jobs" || hasJobs).map((t) => ({
    id: t.id,
    label: t.label,
    href: projectHref(name, t.id),
  }));
  return (
    // `grid-cols-1` keeps a long free host from widening the page on a phone (decision 0195).
    <div className="grid grid-cols-1 gap-6">
      <Header name={name} project={project} />
      {project?.taken_down ? (
        <Notice tone="error">
          {name} was {project.taken_down.said}. It serves nothing; ask the operator if this is wrong.
        </Notice>
      ) : null}
      {project ? <StoppedNotice project={project} onStarted={reload} /> : null}
      {goesOn ? <Old of={going} what="This page is" reads={name} /> : null}
      <TabLinks label={`${name}'s pages`} tabs={tabs} current={tab} />
      {/* The line and the tab are two elements: one that held both would, as it moves down, count all that came in it
          as having jumped. */}
      {project ? (
        <div className={`${TAB_ROOM} min-w-0`}>
          <Tabbed project={project} tab={tab} period={period} reload={reload} />
        </div>
      ) : (
        <p aria-busy="true" className={`${TAB_ROOM} text-sm text-muted-foreground`}>
          Loading {name}…
        </p>
      )}
    </div>
  );
}

export function ProjectPage() {
  const { name, tab, period } = useAsked();
  return (
    <Shell>
      {(me) =>
        name ? (
          <Opened key={name} name={name} tab={tab} period={period} />
        ) : me ? (
          <Notice tone="error">Say which project: /project/?name=…</Notice>
        ) : null
      }
    </Shell>
  );
}
