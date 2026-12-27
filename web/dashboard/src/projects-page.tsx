"use client";

// The home page: the team's projects, each a row that says whether it is up and opens it, and "New project", which
// opens a form to make one from a GitHub repository or to bring one over from Vercel (its code loaded only when asked
// for). A brand-new team sees a guided first-run checklist before a cold empty form. The list waits neither for the
// servers nor for who is signed in, and what is on screen is not moved by what comes after it: the title is first, and a
// card comes in one step with the list, or under all else where the list was there first. The list is read again every
// few seconds while a build is under way, so a row moves on by itself; one that cannot be read again stays, and says that
// it is old.

import type { Project, WhoAmI } from "@weft/sdk";
import { Badge, Button, Card, Notice, Words } from "@weft/ui";
import { useEffect, useState } from "react";

import { browserStorage } from "./browser-storage.ts";
import { FirstRunCard, WorthNextCard } from "./first-run-card.tsx";
import { firstRunOf, showFirstRun, showWorthNext } from "./first-run.ts";
import { deletedWords, tabStorage, takeDeleted } from "./just-deleted.ts";
import { MARKETPLACE_HREF, NETWORKS_HREF, projectHref } from "./links.ts";
import { later, useCodeOf } from "./later.tsx";
import { Reveal } from "./reveal.tsx";
import { Shell } from "./session.tsx";
import { PrivateAddress } from "./private-address.tsx";
import { Coming, Old, useUnanswered } from "./old-answer.tsx";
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
            <span className="min-w-0">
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
              className="relative min-w-0 max-w-full break-all py-0.5 text-sm text-accent underline-offset-4 hover:underline sm:truncate sm:break-normal"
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

/** `waits`: the answer is there, and is not drawn yet, since what comes above it would move it. */
function ProjectList({ read, waits }: { read: Read<readonly Project[]>; waits: boolean }) {
  const going = useUnanswered(read);
  const projects = read.last?.data;
  if (!projects || waits) {
    if (read.error) return <Old of={going} what="This list is" reads="the projects" />;
    return (
      // The page's footer is not seen until the list is there to stand above it, or late (`globals.css`).
      <div data-coming={going.slow ? undefined : ""}>
        <Coming what="projects" slow={going.slow} />
      </div>
    );
  }
  return (
    <>
      <Old of={going} what="This list is" reads="the projects" />
      <Listed projects={projects} />
    </>
  );
}

function Listed({ projects }: { projects: readonly Project[] }) {
  if (projects.length === 0) {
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
      {projects.map((project) => (
        <ProjectRow key={project.id} project={project} />
      ))}
    </ul>
  );
}

/** How long until the list is read again: while a build is under way, one that waits for a server too, as it starts
 * once a server has room, or is still to go live once built; and while no list has come. */
const untilNext = (projects: readonly Project[] | undefined) =>
  !projects || projects.some(({ newest }) => newest?.status === "building" || newest?.going_live) ? 3000 : undefined;

/** Making a project: from a GitHub repository, or brought over from Vercel. */
function NewOrImported({ onMade, appsDomain }: { onMade: () => void; appsDomain: string | undefined }) {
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
  return <NewProject onMade={onMade} other={vercel} appsDomain={appsDomain} />;
}

/** What the page says, once, of a project just deleted from its Settings tab. */
function JustDeleted() {
  // Read after the page is on screen: the static export is built with nothing to read.
  const [said, setSaid] = useState<string>();
  useEffect(() => {
    const gone = takeDeleted(tabStorage());
    if (gone) queueMicrotask(() => setSaid(deletedWords(gone)));
  }, []);
  return said ? <Notice>{said}</Notice> : null;
}

function Projects({ me }: { me: WhoAmI | undefined }) {
  // A list once drawn is never taken back, as by "Skip for now" pressed before the servers have answered.
  // A card that is due only after that stands under all else, or it would push the list down.
  const [drawn, setDrawn] = useState<"with its card" | "before it">();
  const projects = useOperation("projects.list", {}, untilNext, { drawn: Boolean(drawn) });
  const servers = useOperation("servers.list", {}, undefined, { drawn: false });
  // The last list there was: a read refused since takes nothing off the page.
  const data = projects.last?.data;
  const [skipped, setSkipped] = useState(false);

  const state = firstRunOf(servers.last?.data, data ?? []);
  // Which card is due is the projects' to say, and `me`'s, as each person puts a card away for themselves. The servers
  // only say which step of the first is next.
  const guided = data && me && !skipped && showFirstRun(state, me, browserStorage());
  const worthNext = data && me && showWorthNext(state, me, browserStorage());
  // Open New project by itself only once a server exists and there is still no project — never before a server.
  const mayOpen = Boolean(data && me) && !state.hasProject && !guided;
  const formThere = useCodeOf(NewProject, mayOpen);
  const opens = mayOpen && Boolean(state.hasServer);
  // "No projects yet" stands under that form, so it comes with it, or once it is known that none opens. Servers that
  // are refused, or late, hold it back no longer. Whether one opens is not known before `me` is.
  const serversLate = useUnanswered(servers).slow !== undefined;
  const serversComing = !servers.last && !servers.error && !serversLate;
  const held = me ? mayOpen && (serversComing || (opens && !formThere)) : !state.hasProject;
  const draws = Boolean(data) && (Boolean(drawn) || !held);
  if (draws && !drawn) setDrawn(me ? "with its card" : "before it");
  const listWaits = Boolean(data) && !draws;

  // What stands under the list is drawn with it, or with why there is none.
  const listDrawn = draws || Boolean(!data && projects.error);

  function openProjectForm() {
    // Prefer the New project control: Reveal's button carries the action text.
    const named = [...document.querySelectorAll<HTMLButtonElement>("button")].find(
      (el) => el.textContent?.trim() === "New project",
    );
    if (named?.getAttribute("aria-expanded") === "false") named.click();
  }

  const card = guided ? (
    <FirstRunCard
      state={state}
      me={me}
      bills={Boolean(me.bills)}
      onOpenProject={openProjectForm}
      onSkip={() => setSkipped(true)}
    />
  ) : worthNext ? (
    <WorthNextCard me={me} />
  ) : null;

  return (
    // `grid-cols-1` is minmax(0, 1fr): without it an auto column grows to a long free host
    // (`<project>-<scope>.…`) and the page scrolls sideways on a phone (decision 0195).
    <div className="grid grid-cols-1 gap-6">
      <JustDeleted />
      <Reveal
        heading={<h1 className="text-2xl font-semibold tracking-tight">Projects</h1>}
        action="New project"
        openAtFirst={opens && formThere}
      >
        <NewOrImported onMade={projects.reload} appsDomain={me?.apps_domain} />
      </Reveal>
      {drawn === "before it" ? null : card}
      <ProjectList read={projects} waits={listWaits} />
      {/* A network needs two projects to mean anything. */}
      {data && data.length > 1 ? (
        <p className="min-w-0 text-sm text-muted-foreground">
          Which of them reach each other at http://&lt;project&gt;.internal:{" "}
          <a href={NETWORKS_HREF} className="font-medium text-accent underline-offset-4 hover:underline">
            Networks
          </a>
        </p>
      ) : null}
      {listDrawn ? (
        <p className="min-w-0 text-sm text-muted-foreground">
          Databases and other services on your own servers, coming soon:{" "}
          <a href={MARKETPLACE_HREF} className="font-medium text-accent underline-offset-4 hover:underline">
            Marketplace
          </a>
        </p>
      ) : null}
      {drawn === "before it" ? card : null}
    </div>
  );
}

export function ProjectsPage() {
  return <Shell>{(me) => <Projects me={me} />}</Shell>;
}
