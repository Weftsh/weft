"use client";

// The home page: the team's projects, a form to make one, and one to bring one over from Vercel (loaded after the
// list, as tabs are).

import type { Project } from "@weft/sdk";
import { Card, Notice, Words } from "@weft/ui";
import dynamic from "next/dynamic";

import { projectHref } from "./links.ts";
import { Loading } from "./loading.tsx";
import { NewProject } from "./new-project.tsx";
import { Shell } from "./session.tsx";
import { useOperation, type Read } from "./use-operation.ts";

const ImportVercel = dynamic(() => import("./import-vercel.tsx").then((m) => m.ImportVercel), { loading: Loading });

function ProjectRow({ project }: { project: Project }) {
  return (
    <li className="flex flex-col gap-1 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-4">
      <div className="min-w-0">
        <a href={projectHref(project.name)} className="block truncate font-mono text-sm font-medium hover:underline">
          {project.name}
        </a>
        <p className="truncate text-sm text-muted-foreground">
          {project.repo}
          {project.root_directory ? ` · ${project.root_directory}` : ""}
        </p>
      </div>
      <a
        href={project.url}
        className="truncate text-sm text-accent underline-offset-4 hover:underline"
        aria-label={`${project.name} in production: ${project.url}`}
      >
        {project.url.replace(/^https?:\/\//, "")}
      </a>
    </li>
  );
}

function ProjectList({ read }: { read: Read<readonly Project[]> }) {
  if (read.error) return <Notice tone="error">{read.error.message}</Notice>;
  if (!read.data) {
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading projects…
      </p>
    );
  }
  if (read.data.length === 0) {
    return (
      <Card>
        <p className="text-sm">
          <Words text="No projects yet. Make the first one below, import one from Vercel, or use `weft projects create`." />
        </p>
      </Card>
    );
  }
  return (
    <ul aria-label="Projects" className="divide-y divide-border rounded-lg border border-border bg-card">
      {read.data.map((project) => (
        <ProjectRow key={project.id} project={project} />
      ))}
    </ul>
  );
}

function Projects() {
  const projects = useOperation("projects.list", {});
  return (
    <div className="grid gap-6">
      <h1 className="text-2xl font-semibold tracking-tight">Projects</h1>
      <ProjectList read={projects} />
      <NewProject onMade={projects.reload} />
      <ImportVercel onImported={projects.reload} />
    </div>
  );
}

export function ProjectsPage() {
  return <Shell>{() => <Projects />}</Shell>;
}
