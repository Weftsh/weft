"use client";

// A project's deployments, newest first: what each is, where it serves, how its build went; promote a ready one
// to production, or roll production back, without rebuilding. Moving production carries `data-agent-confirm`,
// so a browser agent leaves it to a person (decision 0042). The list is read again every two seconds while a
// build is running.

import { call, type Deployment, type Project } from "@weft/sdk";
import { Badge, Button, Card, Notice, type Tone, Words } from "@weft/ui";
import { useEffect, useState } from "react";

import { DeployForm } from "./deploy-form.tsx";
import { asApiError, useOperation } from "./use-operation.ts";
import { ago, at } from "./when.ts";

const STATUS: Record<Deployment["status"], [string, Tone]> = {
  building: ["Building", "busy"],
  ready: ["Ready", "good"],
  failed: ["Failed", "bad"],
};

const MOVES_PRODUCTION = "Moves production to this deployment, without rebuilding";
const ROLLS_BACK = "Moves production back to the deployment it served before, and holds it there";

function Row({ deployment, onPromote }: { deployment: Deployment; onPromote: () => Promise<void> }) {
  const [label, tone] = STATUS[deployment.status];
  return (
    <li className="grid gap-2 px-4 py-3 sm:grid-cols-[1fr_auto] sm:items-center sm:gap-4">
      <div className="grid min-w-0 gap-1">
        <p className="flex flex-wrap items-center gap-2">
          <Badge tone={tone}>{label}</Badge>
          {deployment.production ? <Badge tone="accent">Production</Badge> : null}
          {deployment.rolled_back ? <Badge>Rolled back</Badge> : null}
          <span className="font-mono text-sm font-medium">{deployment.branch}</span>
          {deployment.commit ? (
            <span className="font-mono text-xs text-muted-foreground">{deployment.commit.slice(0, 7)}</span>
          ) : null}
          <time className="text-xs text-muted-foreground" title={at(deployment.created_at)}>
            {ago(deployment.created_at)}
          </time>
        </p>
        <a href={deployment.url} className="truncate text-sm text-accent underline-offset-4 hover:underline">
          {deployment.url.replace(/^https?:\/\//, "")}
        </a>
        {deployment.status === "building" && deployment.waits ? (
          <p className="text-sm text-muted-foreground">{deployment.waits}</p>
        ) : null}
        {deployment.error ? (
          <pre className="max-h-40 overflow-auto whitespace-pre-wrap break-words rounded-md bg-muted p-2 font-mono text-xs">
            {deployment.error}
          </pre>
        ) : null}
        {deployment.warnings?.length ? (
          <details className="text-sm">
            <summary className="cursor-pointer text-busy">
              {deployment.warnings.length} configuration {deployment.warnings.length === 1 ? "warning" : "warnings"}
            </summary>
            <ul className="mt-1 list-disc pl-5 text-muted-foreground">
              {deployment.warnings.map((warning) => (
                <li key={warning}>{warning}</li>
              ))}
            </ul>
          </details>
        ) : null}
      </div>
      {deployment.status === "ready" && !deployment.production ? (
        <div>
          <Button size="sm" onClick={onPromote} data-agent-confirm={MOVES_PRODUCTION}>
            Promote
          </Button>
        </div>
      ) : null}
    </li>
  );
}

export function Deployments({ project }: { project: Project }) {
  const list = useOperation("deployments.list", { name: project.name });
  const [error, setError] = useState<string>();
  const { reload } = list;
  const building = list.data?.some((d) => d.status === "building") ?? false;
  useEffect(() => {
    if (!building) return;
    const next = setTimeout(reload, 2000);
    return () => clearTimeout(next);
  }, [building, list.data, reload]);

  const act = (work: () => Promise<unknown>) => async () => {
    setError(undefined);
    try {
      await work();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
    reload();
  };
  const name = project.name;
  const serving = list.data?.some((d) => d.production) ?? false;

  return (
    <div className="grid gap-6">
      <Card title="Deploy">
        <DeployForm name={name} onDeployed={reload} />
      </Card>
      <section aria-labelledby="deployments-heading" className="grid gap-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 id="deployments-heading" className="text-base font-semibold">
            Deployments
          </h2>
          {serving ? (
            <Button size="sm" onClick={act(() => call("projects.rollback", { name }))} data-agent-confirm={ROLLS_BACK}>
              Roll back
            </Button>
          ) : null}
        </div>
        {error ? <Notice tone="error">{error}</Notice> : null}
        {list.error ? <Notice tone="error">{list.error.message}</Notice> : null}
        {!list.data && !list.error ? (
          <p aria-busy="true" className="text-sm text-muted-foreground">
            Loading deployments…
          </p>
        ) : null}
        {list.data?.length === 0 ? (
          <Card>
            <p className="text-sm">
              <Words text={`No deployments yet. Deploy main above, or run \`weft deploy ${name}\`.`} />
            </p>
          </Card>
        ) : null}
        {list.data?.length ? (
          <ul aria-label="Deployments" className="divide-y divide-border rounded-lg border border-border bg-card">
            {list.data.map((deployment) => (
              <Row
                key={deployment.id}
                deployment={deployment}
                onPromote={act(() => call("deployments.promote", { name, id: deployment.id }))}
              />
            ))}
          </ul>
        ) : null}
      </section>
    </div>
  );
}
