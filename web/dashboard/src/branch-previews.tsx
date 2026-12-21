"use client";

// The button that turns branch preview deployments on or off, as `weft projects update --branch-previews` does;
// the Settings tab's row says how it stands. Either way changes at once what the next push of a non-production
// branch does.

import { call, type Project } from "@weft/sdk";
import { Button, Notice } from "@weft/ui";
import { useState } from "react";

import { asApiError } from "./use-operation.ts";

export function BranchPreviews({ project, onChanged }: { project: Project; onChanged: () => void }) {
  const enabled = project.branch_previews_enabled !== false;
  const [error, setError] = useState<string>();
  const consequence = enabled
    ? `Stops preview deployments for every branch of ${project.name} except ${project.production_branch}: pushes and pull requests to other branches build nothing until turned on again.`
    : `Turns preview deployments back on for ${project.name}: every branch other than ${project.production_branch} gets a preview again on push.`;
  async function change() {
    setError(undefined);
    try {
      await call("projects.update", {
        name: project.name,
        branch_previews_enabled: enabled ? "off" : "on",
      });
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  }
  return (
    <>
      <Button size="sm" onClick={change} title={consequence}>
        {enabled ? "Turn off branch previews" : "Turn on branch previews"}
      </Button>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </>
  );
}
