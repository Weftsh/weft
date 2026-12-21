"use client";

// The button that turns automatic GitHub push deploys on or off, as `weft projects update --auto-deploy` does;
// the Settings tab's row says how it stands. Either way changes at once what the next push does; a deploy someone
// asks for still builds when off (decision 0200).

import { call, type Project } from "@weft/sdk";
import { Button, Notice } from "@weft/ui";
import { useState } from "react";

import { asApiError } from "./use-operation.ts";

export function AutoDeploy({ project, onChanged }: { project: Project; onChanged: () => void }) {
  const enabled = project.auto_deploy !== false;
  const [error, setError] = useState<string>();
  const consequence = enabled
    ? `Stops automatic deployments from GitHub pushes for ${project.name}: pushes build nothing until turned on again. Deploy a branch or a commit from the dashboard, CLI, or API still works.`
    : `Turns automatic deployments back on for ${project.name}: every push deploys again as before.`;
  async function change() {
    setError(undefined);
    try {
      await call("projects.update", {
        name: project.name,
        auto_deploy: enabled ? "off" : "on",
      });
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  }
  return (
    <>
      <Button size="sm" onClick={change} title={consequence}>
        {enabled ? "Turn off auto-deploy" : "Turn on auto-deploy"}
      </Button>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </>
  );
}
