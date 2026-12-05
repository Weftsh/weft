"use client";

// A project's deployments, newest first: how each build went (its output a click away), what each ready one runs (and a
// warning when its app keeps files on its server's disk, decision 0082), which one production serves, and the address
// of each one an address serves; promote a ready one to production, or roll production back, without rebuilding.
// Moving production carries `data-agent-confirm`, so a browser agent leaves it to a person (decision 0042). "Deploy a
// branch" opens its form above the list (most deploys come from a push or `weft deploy`). The list is read again
// every two seconds while a build is running.

import { call, type Deployment, type Project } from "@weft/sdk";
import { Badge, Button, Card, Notice, Words } from "@weft/ui";
import { useEffect, useState } from "react";

import { later } from "./later.tsx";
import { Reveal } from "./reveal.tsx";
import { servesAt } from "./serves-at.ts";
import { ToServers } from "./to-servers.tsx";
import { WhatItRuns } from "./whats-running.tsx";
import { BuildOutput, DeployForm } from "./tab-code.ts";
import { asApiError, useOperation } from "./use-operation.ts";
import { ago, at } from "./when.ts";

const DiskWarning = later(() => import("./disk-warning.tsx").then((m) => m.DiskWarning), true);

const MOVES_PRODUCTION = "Moves production to this deployment, without rebuilding";
const ROLLS_BACK = "Moves production back to the deployment it served before, and holds it there";

// A build's output is read only once someone opens it: most visits never do. Its code, and the deploy form's
// (most deploys come from a push or `weft deploy`), come once the page is drawn (`tab-code.ts`).
function BuildOutputDetails({ name, deployment }: { name: string; deployment: Deployment }) {
  const [open, setOpen] = useState(false);
  return (
    <details className="text-sm" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary
        className="w-fit cursor-pointer text-muted-foreground hover:text-foreground"
        onPointerEnter={BuildOutput.preload}
        onFocus={BuildOutput.preload}
      >
        Build output
      </summary>
      {open ? <BuildOutput name={name} deployment={deployment} /> : null}
    </details>
  );
}

const STATUS: Record<Deployment["status"], { word: string; dot: string; text: string }> = {
  ready: { word: "Ready", dot: "bg-good", text: "text-muted-foreground" },
  building: { word: "Building", dot: "bg-busy animate-pulse motion-reduce:animate-none", text: "text-busy" },
  failed: { word: "Failed", dot: "bg-danger", text: "text-danger" },
  skipped: { word: "Skipped", dot: "bg-muted-foreground", text: "text-muted-foreground" },
};

const WAITING = { word: "Waiting for a server", dot: "bg-busy", text: "text-busy" };

/** How the build went, as a dot and a word: quiet when it is ready, loud when it is not. */
function Status({ deployment }: { deployment: Deployment }) {
  const waiting = deployment.status === "building" && deployment.waits;
  const { word, dot, text } = waiting ? WAITING : STATUS[deployment.status];
  return (
    <span className={`inline-flex items-center gap-1.5 text-xs font-medium ${text}`}>
      <span aria-hidden="true" className={`size-2 rounded-full ${dot}`} />
      {word}
    </span>
  );
}

interface RowProps {
  /** The project's name. */
  readonly name: string;
  readonly deployment: Deployment;
  /** The address that serves it, if one does. */
  readonly address?: string;
  /** The paths the app's background jobs go to, on production's row. */
  readonly jobs?: readonly string[];
  /** What moves production from this row: promoting it, or rolling back from it. */
  readonly move?: {
    readonly label: "Promote" | "Roll back";
    readonly confirm: string;
    readonly act: () => Promise<void>;
  };
}

function Row({ name, deployment, address, jobs, move }: RowProps) {
  return (
    <li className="grid gap-2 px-4 py-3 sm:grid-cols-[1fr_auto] sm:items-center sm:gap-4">
      <div className="grid min-w-0 gap-1">
        <p className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <Status deployment={deployment} />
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
        {address ? (
          <a href={address} className="truncate text-sm text-accent underline-offset-4 hover:underline">
            {address.replace(/^https?:\/\//, "")} ↗
          </a>
        ) : null}
        {deployment.status === "building" && deployment.waits ? (
          <p className="text-sm text-muted-foreground">
            <Words text={deployment.waits} /> <ToServers />
          </p>
        ) : null}
        {deployment.skipped ? (
          <p className="text-sm text-muted-foreground">
            <Words text={deployment.skipped} />
          </p>
        ) : null}
        {deployment.error ? (
          <pre className="max-h-40 overflow-auto whitespace-pre-wrap break-words rounded-md bg-muted p-2 font-mono text-xs">
            {deployment.error}
          </pre>
        ) : null}
        {deployment.running ? <WhatItRuns name={name} running={deployment.running} jobs={jobs} /> : null}
        {deployment.disk_writes ? <DiskWarning writes={deployment.disk_writes} /> : null}
        <BuildOutputDetails name={name} deployment={deployment} />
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
      {move ? (
        <div>
          <Button size="sm" onClick={move.act} data-agent-confirm={move.confirm}>
            {move.label}
          </Button>
        </div>
      ) : null}
    </li>
  );
}

export function Deployments({ project, onProductionMoved }: { project: Project; onProductionMoved: () => void }) {
  const name = project.name;
  const list = useOperation("deployments.list", { name });
  // The page asks for the jobs too (whether to offer their tab), so this is the same answer, not a second read.
  const jobPaths = useOperation("jobs.list", { name }).data?.jobs.map((job) => job.path);
  const [error, setError] = useState<string>();
  const { data, reload } = list;
  const building = data?.some((d) => d.status === "building") ?? false;
  useEffect(() => {
    if (!building) return;
    const next = setTimeout(reload, 2000);
    return () => clearTimeout(next);
  }, [building, data, reload]);
  // The page's header says what production serves: it is read again when production moves here.
  const live = data?.find((d) => d.production)?.id;
  const shown = project.production?.id;
  useEffect(() => {
    if (data && live !== shown) onProductionMoved();
  }, [data, live, shown, onProductionMoved]);

  const act = (work: () => Promise<unknown>) => async () => {
    setError(undefined);
    try {
      await work();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
    reload();
  };
  const addresses = servesAt(data ?? []);
  const another = (data?.filter((d) => d.status === "ready").length ?? 0) > 1;
  const moveFrom = (deployment: Deployment): RowProps["move"] => {
    if (deployment.production) {
      if (!another) return undefined;
      return { label: "Roll back", confirm: ROLLS_BACK, act: act(() => call("projects.rollback", { name })) };
    }
    if (deployment.status !== "ready") return undefined;
    const promote = () => call("deployments.promote", { name, id: deployment.id });
    return { label: "Promote", confirm: MOVES_PRODUCTION, act: act(promote) };
  };

  return (
    <section aria-labelledby="deployments-heading" className="grid gap-3">
      <Reveal
        heading={
          <h2 id="deployments-heading" className="text-base font-semibold">
            Deployments
          </h2>
        }
        action="Deploy a branch"
        openAtFirst={data?.length === 0}
      >
        {(done) => (
          <Card>
            <DeployForm
              name={name}
              branch={project.production_branch}
              onDeployed={() => {
                reload();
                done();
              }}
            />
          </Card>
        )}
      </Reveal>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {list.error ? <Notice tone="error">{list.error.message}</Notice> : null}
      {!data && !list.error ? (
        <p aria-busy="true" className="text-sm text-muted-foreground">
          Loading deployments…
        </p>
      ) : null}
      {data?.length === 0 ? (
        <Card>
          <p className="text-sm">
            <Words text={`No deployments yet. Deploy \`${project.production_branch}\` above, or run \`weft deploy ${name}\`.`} />
          </p>
        </Card>
      ) : null}
      {data?.length ? (
        <ul aria-label="Deployments" className="divide-y divide-border rounded-lg border border-border bg-card">
          {data.map((deployment) => (
            <Row
              key={deployment.id}
              name={name}
              deployment={deployment}
              address={addresses.get(deployment.id)}
              jobs={deployment.production ? jobPaths : undefined}
              move={moveFrom(deployment)}
            />
          ))}
        </ul>
      ) : null}
    </section>
  );
}
