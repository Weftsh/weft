// That an app went over its memory, with the way to the setting that gives it more: production's in a line above the list
// of deployments, any other's on its row, where "Settings" sits above the row's own stretched link so that both can be
// clicked. Its code loads only for a project that has one to show, and the list waits for it (`deployments.tsx`).

import type { Deployment, OverMemory as Over, Project } from "@weft/sdk";
import { Notice } from "@weft/ui";

import { projectHref } from "./links.ts";
import { canHaveMore, overMemoryOf, startedAgain, wentOver } from "./over-memory-words.ts";
import { ago, at } from "./when.ts";

function Went({ over, production }: { over: Over; production: boolean }) {
  return (
    <>
      {wentOver(over, production)} <time title={at(over.last)}>{ago(over.last)}</time> {startedAgain(over)}
    </>
  );
}

function GiveMore({ name }: { name: string }) {
  return (
    <>
      Give it more in{" "}
      <a
        href={projectHref(name, "settings")}
        className="relative font-medium text-accent underline-offset-4 hover:underline"
      >
        Settings
      </a>
      , then deploy.
    </>
  );
}

/** The line of `deployment`, where there is one: a note of its own for production, which stands above the list. */
export function OverMemory({ project, deployment }: { project: Project; deployment: Deployment }) {
  const over = overMemoryOf(project, deployment);
  if (!over) return null;
  const more = canHaveMore(over) ? <GiveMore name={project.name} /> : null;
  if (deployment.production) {
    return (
      <Notice>
        <Went over={over} production /> {more}
      </Notice>
    );
  }
  return (
    <p className="text-sm">
      <span className="font-medium text-busy">
        <Went over={over} production={false} />
      </span>{" "}
      <span className="text-muted-foreground">{more}</span>
    </p>
  );
}
