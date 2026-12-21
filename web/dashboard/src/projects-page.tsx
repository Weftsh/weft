"use client";

// The home page: the team's projects, each a row that says whether it is up and opens it, and "New project", which
// opens a form to make one from a GitHub repository or to bring one over from Vercel (its code loaded only when asked
// for). A brand-new team sees a guided first-run checklist before a cold empty form. The list is read again every few
// seconds while a build is under way, so a row moves on by itself.

import type { Project, WhoAmI } from "@weft/sdk";
import { Badge, Button, Card, Notice, Words } from "@weft/ui";
import { useEffect, useState } from "react";

import { FirstRunCard, WorthNextCard } from "./first-run-card.tsx";
import { browserStorage, firstRunOf, showFirstRun, showWorthNext } from "./first-run.ts";
import { MARKETPLACE_HREF, NETWORKS_HREF, projectHref } from "./links.ts";
import { later } from "./later.tsx";
import { Reveal } from "./reveal.tsx";
import { Shell } from "./session.tsx";
import { PrivateAddress } from "./private-address.tsx";
import { NewProject } from "./tab-code.ts";
import { type Standing, standingOf } from "./standing.ts";
import { ToServers } from "./to-servers.tsx";
import { useOperation, type Read } from "./use-operation.ts";

const ImportVercel = later(() => import("./import-vercel.tsx").then((m) => m.ImportVercel));

const DOT: Record<Standing["tone"], string> = {
  good: "bg-good",
  busy: "bg-busy animate-pulse motion-reduce:animate-none",
  waits: "bg-busy",
  bad: "bg-danger",
  neutral: "border border-muted-foreground/60",
};

const STATE: Record<Standing["tone"], string> = {
  good: "text-good",
  busy: "text-busy",
  waits: "text-busy",
  bad: "text-danger",
  neutral: "text-foreground",
};

function ProjectRow({ project }: { project: Project }) {
  // What the row is for: is the app up, and is anything under way or broken since. The whole row opens the project
  // (its name's link stretches over it); production's address, once it serves, is a link of its own.
  const standing = standingOf(project);
  return (
    <li className="relative flex min-w-0 gap-3 overflow-hidden px-4 py-3 hover:bg-muted/60">
      <span aria-hidden="true" className={`mt-1.5 size-2.5 shrink-0 rounded-full ${DOT[standing.tone]}`} />
      <div className="flex min-w-0 flex-1 flex-col gap-1 sm:flex-row sm:items-center sm:justify-between sm:gap-4">
        <div className="min-w-0">
          <a
            href={projectHref(project.name)}
            className="block truncate font-mono text-sm font-semibold after:absolute after:inset-0 after:content-['']"
          >
            {project.name}
          </a>
          <p className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm text-muted-foreground">
            <span className="min-w-0 break-words">
              <span className={`font-medium ${STATE[standing.tone]}`}>{standing.state}</span> ·{" "}
              <Words text={standing.detail} />
              {standing.tone === "waits" ? (
                <>
                  {" "}
                  <ToServers />
                </>
              ) : null}
            </span>
            {standing.since ? <Badge tone={standing.since.tone}>{standing.since.text}</Badge> : null}
          </p>
        </div>
        {project.production && !project.taken_down ? (
          project.private ? (
            <PrivateAddress url={project.url} />
          ) : (
            <a
              href={project.url}
              className="relative min-w-0 max-w-full break-all text-sm text-accent underline-offset-4 hover:underline sm:truncate sm:break-normal"
              aria-label={`${project.name} in production: ${project.url}`}
            >
              {project.url.replace(/^https?:\/\//, "")} ↗
            </a>
          )
        ) : null}
      </div>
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
        <p className="text-sm text-muted-foreground">
          No projects yet. When a server is connected, pick a repository above and deploy — your live URL appears here.
        </p>
      </Card>
    );
  }
  return (
    <ul
      aria-label="Projects"
      className="min-w-0 divide-y divide-border overflow-hidden rounded-lg border border-border bg-card"
    >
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

/** What the page says of a project just deleted from its Settings tab (`?deleted=<name>&domains=<a,b>`). */
function deletedWords(): string | undefined {
  if (typeof window === "undefined") return undefined;
  const query = new URLSearchParams(window.location.search);
  const name = query.get("deleted");
  if (!name) return undefined;
  const domains = (query.get("domains") ?? "").split(",").filter(Boolean);
  const left = domains.map((domain) => ` ${domain} pointed at it: remove its DNS record.`).join("");
  return `Deleted ${name}. Its deployments, variables and domains are gone, its apps stop within seconds, and its servers get their memory back.${left}`;
}

function JustDeleted() {
  // Read after the page is on screen: the static export is built with no query string.
  const [said, setSaid] = useState<string>();
  useEffect(() => {
    const words = deletedWords();
    if (words) queueMicrotask(() => setSaid(words));
  }, []);
  return said ? <Notice>{said}</Notice> : null;
}

function Projects({ me }: { me: WhoAmI }) {
  const projects = useOperation("projects.list", {});
  const servers = useOperation("servers.list", {});
  const { data, reload } = projects;
  const [skipped, setSkipped] = useState(false);
  // A build waiting for a server is read again too: it starts once a server has room.
  const building = data?.some((project) => project.newest?.status === "building") ?? false;
  useEffect(() => {
    if (!building) return;
    const next = setTimeout(reload, 3000);
    return () => clearTimeout(next);
  }, [building, data, reload]);

  const serverList = servers.data ?? [];
  const projectList = data ?? [];
  const ready = Boolean(servers.data && data);
  const state = firstRunOf(serverList, projectList);
  const guided = ready && !skipped && showFirstRun(state, me, browserStorage());
  const worthNext = ready && showWorthNext(state, me, browserStorage());
  // Open New project by itself only once a server exists and there is still no project — never before a server.
  const openNewAtFirst = ready && state.hasServer && !state.hasProject && !guided;

  function openProjectForm() {
    // Prefer the New project control: Reveal's button carries the action text.
    const named = [...document.querySelectorAll<HTMLButtonElement>("button")].find(
      (el) => el.textContent?.trim() === "New project",
    );
    if (named?.getAttribute("aria-expanded") === "false") named.click();
  }

  return (
    // `grid-cols-1` is minmax(0, 1fr): without it an auto column grows to a long free host
    // (`<project>-<scope>.…`) and the page scrolls sideways on a phone (decision 0195).
    <div className="grid grid-cols-1 gap-6">
      <JustDeleted />
      {guided ? (
        <FirstRunCard
          state={state}
          me={me}
          bills={Boolean(me.bills)}
          onOpenProject={openProjectForm}
          onSkip={() => setSkipped(true)}
        />
      ) : null}
      {worthNext ? <WorthNextCard me={me} /> : null}
      <Reveal
        heading={<h1 className="text-2xl font-semibold tracking-tight">Projects</h1>}
        action="New project"
        openAtFirst={openNewAtFirst}
      >
        <NewOrImported onMade={projects.reload} />
      </Reveal>
      <ProjectList read={projects} />
      {/* A network needs two projects to mean anything. */}
      {data && data.length > 1 ? (
        <p className="min-w-0 break-words text-sm text-muted-foreground">
          Which of them reach each other at http://&lt;project&gt;.internal:{" "}
          <a href={NETWORKS_HREF} className="font-medium text-accent underline-offset-4 hover:underline">
            Networks
          </a>
        </p>
      ) : null}
      <p className="min-w-0 break-words text-sm text-muted-foreground">
        Databases and other curated services on your servers:{" "}
        <a href={MARKETPLACE_HREF} className="font-medium text-accent underline-offset-4 hover:underline">
          Marketplace
        </a>
      </p>
    </div>
  );
}

export function ProjectsPage() {
  return <Shell>{(me) => <Projects me={me} />}</Shell>;
}
