"use client";

// A project's page: its name, repository and production address, and a tab for each thing a member drives
// (deployments, variables, domains, logs, access, settings). Which project and tab are in the query string. Deployments,
// the tab most visits are for, comes with the page; every other tab's code loads when it is opened, so the page
// stays within its JavaScript budget however many tabs there are (decision 0042).

import type { Project } from "@weft/sdk";
import { Notice, TabLinks } from "@weft/ui";
import dynamic from "next/dynamic";
import { useSearchParams } from "next/navigation";

import { Deployments } from "./deployments.tsx";
import { isTab, projectHref, TABS, type Tab } from "./links.ts";
import { Loading } from "./loading.tsx";
import { Shell } from "./session.tsx";
import { useOperation } from "./use-operation.ts";

const Variables = dynamic(() => import("./variables.tsx").then((m) => m.Variables), { loading: Loading });
const Domains = dynamic(() => import("./domains.tsx").then((m) => m.Domains), { loading: Loading });
const Logs = dynamic(() => import("./logs.tsx").then((m) => m.Logs), { loading: Loading });
const Access = dynamic(() => import("./access.tsx").then((m) => m.Access), { loading: Loading });
const Settings = dynamic(() => import("./settings.tsx").then((m) => m.Settings), { loading: Loading });

function Header({ project }: { project: Project }) {
  return (
    <div className="grid gap-1">
      <a href="/" className="text-sm text-muted-foreground hover:text-foreground">
        ← Projects
      </a>
      <h1 className="break-all font-mono text-2xl font-semibold tracking-tight">{project.name}</h1>
      <p className="flex flex-wrap gap-x-3 gap-y-1 text-sm text-muted-foreground">
        <span>
          {project.repo}
          {project.root_directory ? ` · ${project.root_directory}` : ""}
        </span>
        <a href={project.url} className="break-all text-accent underline-offset-4 hover:underline">
          {project.url.replace(/^https?:\/\//, "")}
        </a>
      </p>
    </div>
  );
}

function Opened({ name, tab }: { name: string; tab: Tab }) {
  const project = useOperation("projects.get", { name });
  if (project.error) return <Notice tone="error">{project.error.message}</Notice>;
  if (!project.data) {
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading {name}…
      </p>
    );
  }
  const tabs = TABS.map((t) => ({ id: t.id, label: t.label, href: projectHref(name, t.id) }));
  return (
    <div className="grid gap-6">
      <Header project={project.data} />
      <TabLinks label={`${name}'s pages`} tabs={tabs} current={tab} />
      {tab === "deployments" ? <Deployments project={project.data} /> : null}
      {tab === "variables" ? <Variables project={project.data} /> : null}
      {tab === "domains" ? <Domains project={project.data} /> : null}
      {tab === "logs" ? <Logs project={project.data} /> : null}
      {tab === "access" ? <Access project={project.data} /> : null}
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
      {() => (name ? <Opened key={name} name={name} tab={tab} /> : <Notice tone="error">Say which project: /project/?name=…</Notice>)}
    </Shell>
  );
}
