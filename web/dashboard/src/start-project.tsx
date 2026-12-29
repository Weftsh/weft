"use client";

// Starting a stopped project, as `weft projects start` does (decision 1829): the button, and the notice that has it on
// each tab of the project's page, under its name. Its code comes beside the project's own read (`preload.ts`),
// and holds none of the question that stopping asks (`stop-project.tsx`). A person's alone, though it asks nothing: an agent may not.

import { call, type Project } from "@weft/sdk";
import { Button, Notice } from "@weft/ui";
import { useRef, useState } from "react";

import { asApiError } from "./api-error.ts";
import { projectHref } from "./links.ts";

/** "Start", with why it was refused under it. */
export function StartButton({ name, onStarted }: { name: string; onStarted: () => void }) {
  const [refused, setRefused] = useState<string>();
  const start = async () => {
    setRefused(undefined);
    try {
      await call("projects.start", { name });
      onStarted();
    } catch (thrown) {
      setRefused(asApiError(thrown).message);
    }
  };
  return (
    <>
      <Button
        size="sm"
        onClick={start}
        aria-label={`Start ${name}`}
        data-agent-confirm={`Starts all of ${name} again, production too: what ran before it was stopped.`}
      >
        Start
      </Button>
      {refused ? <Notice tone="error">{refused}</Notice> : null}
    </>
  );
}

/** That the project is stopped, or still stopping and on which server, with the way to start it; nothing for one that
 * runs, or is taken down, which says more. */
export function StoppedNotice({ project, onStarted }: { project: Project; onStarted: () => void }) {
  const { name } = project;
  const stopped = project.taken_down ? undefined : project.stopped;
  const line = useRef<HTMLParagraphElement>(null);
  const [wasStopped, setWasStopped] = useState(false);
  if (stopped && !wasStopped) setWasStopped(true);
  const started = wasStopped && !project.stopped;
  return (
    <>
      {/* What a screen reader is told, once for each state: the notice's own words count seconds. */}
      <p ref={line} role="status" tabIndex={-1} className="sr-only">
        {stopped ? `${name} is ${stopped.state}` : started ? `${name} is started` : null}
      </p>
      {stopped ? (
        <Notice>
          <div aria-live="off" className="flex flex-wrap items-center gap-x-4 gap-y-2">
            <p className="min-w-0 flex-1 basis-60 wrap-anywhere">
              {stopped.said}.
              {stopped.starts_with ? (
                <>
                  {" "}
                  <a
                    href={projectHref(name, "deployments")}
                    className="whitespace-nowrap font-medium text-accent underline-offset-4 hover:underline"
                  >
                    See that deployment
                  </a>
                </>
              ) : null}
            </p>
            <StartButton
              name={name}
              onStarted={() => {
                // The button goes with the notice: whoever pressed it carries on from here, before the tabs.
                line.current?.focus();
                onStarted();
              }}
            />
          </div>
        </Notice>
      ) : null}
    </>
  );
}
