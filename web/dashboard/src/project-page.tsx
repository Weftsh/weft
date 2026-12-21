"use client";

// A project's page: its name, repository and production address, with whether production is up, and a tab for each
// thing a member drives (deployments, variables, domains, logs, metrics, access, settings), and its background jobs
// once it has queued one. Which project and tab are in the query string. Deployments, the tab most visits are for, comes with the page; every other tab's code loads
// when it is opened, so the page stays within its JavaScript budget however many tabs there are (decision 0042).

import type { Project } from "@weft/sdk";
import { Badge, Notice, TabLinks } from "@weft/ui";
import { useSearchParams } from "next/navigation";

import { Deployments } from "./deployments.tsx";
import { isTab, projectHref, TABS, type Tab } from "./links.ts";
import { LiveUrl } from "./live-url.tsx";
import { PrivateAddress } from "./private-address.tsx";
import { Shell } from "./session.tsx";
import { Access, Domains, Jobs, Logs, Metrics, Settings, Variables } from "./tab-code.ts";
import { standing } from "./uptime-words.ts";
import { useOperation } from "./use-operation.ts";

/** Whether Weft's checks from outside find production up, beside its address; nothing before the first. */
function Uptime({ name }: { name: string }) {
  const uptime = useOperation("uptime.get", { name });
  const said = uptime.data ? standing(uptime.data) : undefined;
  if (!said) return null;
  if (!said.detail) {
    return (
      <span title={said.title}>
        <Badge tone={said.tone}>{said.text}</Badge>
      </span>
    );
  }
  // Down: a button anyone can tap, click or reach by keyboard to read since when, in their time zone, and why.
  return (
    <details className="inline-block">
      <summary
        title={said.title}
        aria-label={`${said.text}: show why`}
        className="inline-flex cursor-pointer list-none rounded-full focus-visible:outline-2 [&::-webkit-details-marker]:hidden"
      >
        <Badge tone={said.tone}>{said.text} ▾</Badge>
      </summary>
      <p role="note" className="mt-1 max-w-xs rounded-md border bg-background p-2 text-xs text-foreground">
        {said.detail}
      </p>
    </details>
  );
}

function Header({ project }: { project: Project }) {
  // Which code it is, and where production serves it: an address only once one does.
  const autoDeployOff = project.auto_deploy === false;
  return (
    <div className="grid min-w-0 gap-1 overflow-hidden">
      <a href="/" className="text-sm text-muted-foreground hover:text-foreground">
        ← Projects
      </a>
      <h1 className="min-w-0 break-all font-mono text-2xl font-semibold tracking-tight">{project.name}</h1>
      <p className="flex min-w-0 flex-wrap gap-x-3 gap-y-1 text-sm text-muted-foreground">
        <span className="min-w-0 break-all">
          {project.repo}
          {project.root_directory ? ` · ${project.root_directory}` : ""}
        </span>
        {autoDeployOff ? (
          <span title="GitHub pushes do not deploy; deploy a branch or commit by hand">
            <Badge tone="neutral">Auto-deploy off</Badge>
          </span>
        ) : null}
        {project.taken_down ? null : project.production && project.private ? (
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
      </p>
    </div>
  );
}

function Opened({ name, tab, hours }: { name: string; tab: Tab; hours: string | null }) {
  const project = useOperation("projects.get", { name });
  // The Jobs tab only once there is a job to show; the tab reads the same answer, so this costs no second read.
  const hasJobs = (useOperation("jobs.list", { name }).data?.jobs.length ?? 0) > 0;
  if (project.error) return <Notice tone="error">{project.error.message}</Notice>;
  if (!project.data) {
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading {name}…
      </p>
    );
  }
  const tabs = TABS.filter((t) => t.id !== "jobs" || tab === "jobs" || hasJobs).map((t) => ({
    id: t.id,
    label: t.label,
    href: projectHref(name, t.id),
  }));
  return (
    // `grid-cols-1` keeps a long free host from widening the page on a phone (decision 0195).
    <div className="grid grid-cols-1 gap-6">
      <Header project={project.data} />
      {project.data.taken_down ? (
        <Notice tone="error">
          {name} was {project.data.taken_down.said}. It serves nothing; ask the operator if this is wrong.
        </Notice>
      ) : null}
      <TabLinks label={`${name}'s pages`} tabs={tabs} current={tab} />
      {tab === "deployments" ? <Deployments project={project.data} onProductionMoved={project.reload} /> : null}
      {tab === "variables" ? <Variables project={project.data} /> : null}
      {tab === "domains" ? <Domains project={project.data} /> : null}
      {tab === "logs" ? <Logs project={project.data} /> : null}
      {tab === "metrics" ? <Metrics project={project.data} hours={hours} /> : null}
      {tab === "jobs" ? <Jobs project={project.data} /> : null}
      {tab === "access" ? <Access project={project.data} onChanged={project.reload} /> : null}
      {tab === "settings" ? <Settings project={project.data} onChanged={project.reload} /> : null}
    </div>
  );
}

export function ProjectPage() {
  const query = useSearchParams();
  const name = query.get("name") ?? "";
  const asked = query.get("tab");
  const tab: Tab = isTab(asked) ? asked : "deployments";
  return (
    <Shell>
      {() =>
        name ? (
          <Opened key={name} name={name} tab={tab} hours={query.get("hours")} />
        ) : (
          <Notice tone="error">Say which project: /project/?name=…</Notice>
        )
      }
    </Shell>
  );
}
