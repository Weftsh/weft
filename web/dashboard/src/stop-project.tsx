"use client";

// The Settings tab's line that stops all of a project, as `weft projects stop` does (decision 1829), after asking; and,
// while it is stopped, starts it again, which asks nothing. No name is typed: either is undone by the other.

import { call, type Project } from "@weft/sdk";
import { Confirm } from "@weft/ui";
import { useEffect, useRef } from "react";

import { Setting } from "./setting.tsx";
import { StartButton } from "./start-project.tsx";

export function StopProject({ project, onChanged }: { project: Project; onChanged: () => void }) {
  const { name } = project;
  const stopped = project.stopped !== undefined;
  const button = useRef<HTMLDivElement>(null);
  const pressed = useRef(false);
  useEffect(() => {
    // The button that was pressed is gone, and with it the focus: the one in its place takes it.
    if (pressed.current && document.activeElement === document.body)
      button.current?.querySelector<HTMLElement>("button")?.focus();
    pressed.current = false;
  }, [stopped]);
  const changed = () => {
    pressed.current = true;
    onChanged();
  };
  const stop = async () => {
    await call("projects.stop", { name });
    changed();
  };
  return (
    <Setting
      label={stopped ? "Start project" : "Stop project"}
      state={
        stopped
          ? "What ran before runs again within seconds, and nothing is built."
          : "All of it stops: production, previews, workers, crons and jobs. Variables, domains and deployments stay."
      }
      action={
        <div ref={button} className="grid justify-items-start gap-2 sm:justify-items-end">
          {stopped ? (
            <StartButton name={name} onStarted={changed} />
          ) : (
            <Confirm
              verb="Stop"
              subject={name}
              title={`Stop ${name}?`}
              consequence="Its visitors see that it is stopped, and a push does not start it. Start it again whenever you like."
              undoable
              action={stop}
            />
          )}
        </div>
      }
    />
  );
}
