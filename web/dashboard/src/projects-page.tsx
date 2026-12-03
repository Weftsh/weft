"use client";

// The home page: the team's projects, each a row that opens it, and "New project", which opens a form to make one
// from a GitHub repository or to bring one over from Vercel (its code loaded only when asked for).

import type { Project } from "@weft/sdk";
import { Button, Card, Notice, Words } from "@weft/ui";
import { useState } from "react";

import { projectHref } from "./links.ts";
import { later } from "./later.tsx";
import { NewProject } from "./new-project.tsx";
import { Reveal } from "./reveal.tsx";
import { Shell } from "./session.tsx";
import { useOperation, type Read } from "./use-operation.ts";

const ImportVercel = later(() => import("./import-vercel.tsx").then((m) => m.ImportVercel));

function ProjectRow({ project }: { project: Project }) {
  // The whole row opens the project (its name's link stretches over it); production's address is a link of its own.
  return (
    <li className="relative flex flex-col gap-1 px-4 py-3 hover:bg-muted/60 sm:flex-row sm:items-center sm:justify-between sm:gap-4">
      <div className="min-w-0">
        <a
          href={projectHref(project.name)}
          className="block truncate font-mono text-sm font-semibold after:absolute after:inset-0 after:content-['']"
        >
          {project.name}
        </a>
        <p className="truncate text-sm text-muted-foreground">
          {project.repo}
          {project.root_directory ? ` · ${project.root_directory}` : ""}
        </p>
      </div>
      <a
        href={project.url}
        className="relative truncate text-sm text-accent underline-offset-4 hover:underline"
        aria-label={`${project.name} in production: ${project.url}`}
      >
        {project.url.replace(/^https?:\/\//, "")} ↗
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
          <Words text="No projects yet: make the first above, or run `weft projects create`." />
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

/** Making a project: from a GitHub repository, or brought over from Vercel. */
function NewOrImported({ onMade }: { onMade: () => void }) {
  const [from, setFrom] = useState<"github" | "vercel">("github");
  if (from === "vercel") {
    const back = (
      <Button variant="ghost" size="sm" onClick={() => setFrom("github")}>
        From a GitHub repository instead
      </Button>
    );
    return <ImportVercel onImported={onMade} other={back} />;
  }
  const vercel = (
    <Button variant="ghost" size="sm" onClick={() => setFrom("vercel")}>
      Import from Vercel instead
    </Button>
  );
  return <NewProject onMade={onMade} other={vercel} />;
}

function Projects() {
  const projects = useOperation("projects.list", {});
  return (
    <div className="grid gap-6">
      <Reveal
        heading={<h1 className="text-2xl font-semibold tracking-tight">Projects</h1>}
        action="New project"
        openAtFirst={projects.data?.length === 0}
      >
        <NewOrImported onMade={projects.reload} />
      </Reveal>
      <ProjectList read={projects} />
    </div>
  );
}

export function ProjectsPage() {
  return <Shell>{() => <Projects />}</Shell>;
}
