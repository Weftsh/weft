"use client";

// The button that turns Dockerfile worker-only on or off, as `weft projects update --worker-only` does;
// the Settings tab's row says how it stands. Applies from the next deploy (decision 0206).

import { call, type Project } from "@weft/sdk";
import { Button, Notice } from "@weft/ui";
import { useState } from "react";

import { asApiError } from "./use-operation.ts";

export function WorkerOnly({ project, onChanged }: { project: Project; onChanged: () => void }) {
  const enabled = project.worker_only === true;
  const [error, setError] = useState<string>();
  const consequence = enabled
    ? `Turns ${project.name} back to a web process: its next Dockerfile deploy must listen on PORT again.`
    : `Makes ${project.name}'s next Dockerfile deploy a background worker with no HTTP PORT. Uptime checks pause while this is on.`;
  async function change() {
    setError(undefined);
    try {
      await call("projects.update", {
        name: project.name,
        worker_only: enabled ? "off" : "on",
      });
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  }
  return (
    <>
      <Button size="sm" onClick={change} title={consequence}>
        {enabled ? "Turn off worker-only" : "Turn on worker-only"}
      </Button>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </>
  );
}
