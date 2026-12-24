"use client";

// A project's deployments, newest first: how each build went (its output a click away), whether each ready one's app
// runs, idles (and when it freezes) or sleeps until the next visit (decision 0097), what it runs (and a
// warning when its app keeps files on its server's disk, decision 0082), which one production serves, and the address
// of each one an address serves; promote a ready one to production, or roll production back, without rebuilding while
// its server has its build.
// Moving production carries `data-agent-confirm`, so a browser agent leaves it to a person (decision 0042). "Deploy a
// branch" opens its form above the list (most deploys come from a push or `weft deploy`). The list is read again
// every two seconds while a build is running, and every half minute while an app is idle or waking; one that cannot be
// read again stays, and says that it is old.

import { call, type Deployment, type Project } from "@weft/sdk";
import { Badge, Button, Card, Notice, Words } from "@weft/ui";
import { useEffect, useRef, useState, type MutableRefObject } from "react";

import { APP_STATUS, appNote, movingOver, runsOn } from "./app-words.ts";
import { CommitOnRow } from "./commit-on-row.tsx";
import { later } from "./later.tsx";
import { LiveUrl } from "./live-url.tsx";
import { Coming, isOld, Old, useUnanswered } from "./old-answer.tsx";
import { PrivateAddress } from "./private-address.tsx";
import { Reveal } from "./reveal.tsx";
import { servesAt } from "./serves-at.ts";
import { ToServers } from "./to-servers.tsx";
import { WhatItRuns } from "./whats-running.tsx";
import { BuildOutput, DeployForm } from "./tab-code.ts";
import { asApiError, useOperation } from "./use-operation.ts";
import { ago, at } from "./when.ts";

const DiskWarning = later(() => import("./disk-warning.tsx").then((m) => m.DiskWarning), true);
const DeployRunTimeline = later(() => import("./deploy-run-timeline.tsx").then((m) => m.DeployRunTimeline), true);
const ConfigWarnings = later(() => import("./config-warnings.tsx").then((m) => m.ConfigWarnings), true);

const MOVES_PRODUCTION = "Moves production to this deployment. A preview is built again as production's first";
const ROLLS_BACK = "Moves production back to the deployment it served before, and holds it there";

// A build's output is read only once someone opens it: most visits never do. Its code, and the deploy form's
// (most deploys come from a push or `weft deploy`), come once the page is drawn (`tab-code.ts`).
function BuildOutputDetails({
  name,
  deployment,
  openRef,
  openAtFirst = false,
}: {
  name: string;
  deployment: Deployment;
  /** Lets Raw logs on the timeline open this details element. */
  openRef?: MutableRefObject<(() => void) | undefined>;
  /** First deploy: open the build log so progress is visible without a click. */
  openAtFirst?: boolean;
}) {
  const [open, setOpen] = useState(openAtFirst);
  const details = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    if (openAtFirst) BuildOutput.preload();
  }, [openAtFirst]);
  useEffect(() => {
    if (!openRef) return;
    openRef.current = () => {
      const el = details.current;
      if (el && !el.open) el.open = true;
      setOpen(true);
    };
    return () => {
      openRef.current = undefined;
    };
  }, [openRef]);
  return (
    <details ref={details} className="text-sm" open={open} onToggle={(event) => setOpen(event.currentTarget.open)}>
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

/** How the build went, as a dot and a word: quiet when it is ready, loud when it is not. A ready one says what its app
 * is doing once its server has said (decision 0097). */
function Status({ deployment }: { deployment: Deployment }) {
  const waiting = deployment.status === "building" && deployment.waits;
  const app = deployment.status === "ready" ? deployment.app : undefined;
  const { word, dot, text } = waiting ? WAITING : app ? APP_STATUS[app.state] : STATUS[deployment.status];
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
  /** When the list was read, once it is old. */
  readonly oldSince: number | undefined;
  /** The address that serves it, if one does. */
  readonly address?: string;
  /** Whether that address is a private project's, which only the projects in its networks reach (decision 0167). */
  readonly isPrivate?: boolean;
  /** Open build output without a click (the project's very first deployment). */
  readonly openBuildAtFirst?: boolean;
  /** What production's server serves until it has this deployment's build (decision 0036). */
  readonly over?: string;
  /** The paths the app's background jobs go to, on production's row. */
  readonly jobs?: readonly string[];
  /** What moves production from this row: promoting it, or rolling back from it. */
  readonly move?: {
    readonly label: "Promote" | "Roll back";
    /** The button's name: its label, and for Promote which deployment, so each row's is its own. */
    readonly names: string;
    readonly confirm: string;
    readonly act: () => Promise<void>;
  };
}

function Row({ name, deployment, oldSince, address, isPrivate, openBuildAtFirst, over, jobs, move }: RowProps) {
  const building = deployment.status === "building";
  const finished = deployment.status === "ready" || deployment.status === "failed";
  const [runDetails, setRunDetails] = useState(false);
  const openBuildOutput = useRef<(() => void) | undefined>(undefined);
  return (
    <li className="grid min-w-0 grid-cols-1 gap-2 overflow-hidden px-4 py-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-start sm:gap-4">
      {/* One column no wider than the row, where a word too long for it breaks: a build's reason may hold a hash. */}
      <div className="grid min-w-0 grid-cols-1 gap-1">
        <p data-deploy-header className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <Status deployment={deployment} />
          {deployment.production ? <Badge tone="accent">Production</Badge> : null}
          {deployment.rolled_back ? <Badge>Rolled back</Badge> : null}
          <span className="font-mono text-sm font-medium">{deployment.branch}</span>
          <time className="text-xs text-muted-foreground" title={at(deployment.created_at)}>
            {ago(deployment.created_at)}
          </time>
        </p>
        <CommitOnRow deployment={deployment} />
        {address && isPrivate ? <PrivateAddress url={address} /> : null}
        {address && !isPrivate ? (
          <LiveUrl
            url={address}
            // Distinct from the header's "production" so two Copy/Open controls are not the same name (decision 0165).
            label={deployment.production ? `${deployment.branch} production` : deployment.branch}
          />
        ) : null}
        {deployment.status === "ready" && deployment.app && appNote(deployment.app) ? (
          <p className="text-sm text-muted-foreground">{appNote(deployment.app)}</p>
        ) : null}
        {deployment.runs_on && runsOn(deployment.runs_on) ? (
          <p className="text-sm text-muted-foreground">{runsOn(deployment.runs_on)}</p>
        ) : null}
        {over ? (
          <p className="text-sm text-muted-foreground">
            <Words text={over} />
          </p>
        ) : null}
        {building && deployment.waits ? (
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
          <pre className="max-h-40 overflow-auto whitespace-pre-wrap rounded-md bg-muted p-2 font-mono text-xs">
            {deployment.error}
          </pre>
        ) : null}
        {/* Live timeline on an active build; finished rows keep a single Run details disclosure into the steps. */}
        {building ? (
          <DeployRunTimeline
            name={name}
            deployment={deployment}
            oldSince={oldSince}
            onOpenLogs={() => openBuildOutput.current?.()}
          />
        ) : null}
        {finished ? (
          <details className="text-sm" onToggle={(event) => setRunDetails(event.currentTarget.open)}>
            <summary className="w-fit cursor-pointer text-muted-foreground hover:text-foreground">Run details</summary>
            {runDetails ? (
              <div className="mt-2">
                <DeployRunTimeline
                  name={name}
                  deployment={deployment}
                  oldSince={oldSince}
                  collapsible={false}
                  onOpenLogs={() => openBuildOutput.current?.()}
                />
              </div>
            ) : null}
          </details>
        ) : null}
        {deployment.running ? <WhatItRuns name={name} running={deployment.running} jobs={jobs} /> : null}
        {deployment.disk_writes ? <DiskWarning writes={deployment.disk_writes} /> : null}
        <BuildOutputDetails
          name={name}
          deployment={deployment}
          openRef={openBuildOutput}
          openAtFirst={openBuildAtFirst}
        />
        {deployment.warnings?.length ? <ConfigWarnings warnings={deployment.warnings} /> : null}
      </div>
      {move ? (
        <div className="sm:pt-0.5">
          <Button size="sm" onClick={move.act} data-agent-confirm={move.confirm} aria-label={move.names}>
            {move.label}
          </Button>
        </div>
      ) : null}
    </li>
  );
}

/** How long until the list is read again. An idle app's "freezes in" counts down, a waking one is soon running, and a
 * build production waits for ends: read again while any is shown, sooner while one is building or no list has come. */
function untilNext(list: readonly Deployment[] | undefined): number | undefined {
  if (!list || list.some((d) => d.status === "building")) return 2000;
  const settling = (d: Deployment) =>
    d.app?.state === "idle" || d.app?.state === "waking" || d.moving_over !== undefined;
  return list.some(settling) ? 30_000 : undefined;
}

/** How long after production is pointed elsewhere its server has said whether it serves it, or builds it first. */
const POINTED_MS = 3000;

export function Deployments({ project, onProductionMoved }: { project: Project; onProductionMoved: () => void }) {
  const name = project.name;
  const list = useOperation("deployments.list", { name }, untilNext);
  // The page asks for the jobs too (whether to offer their tab), so this is the same answer, not a second read.
  const jobPaths = useOperation("jobs.list", { name }).data?.jobs.map((job) => job.path);
  const [error, setError] = useState<string>();
  const { reload, reloadAndAgainIn } = list;
  const going = useUnanswered(list);
  // The last list there was: a read refused since takes nothing off the page.
  const data = list.last?.data;
  // The page's header says what production serves: it is read again when production moves here.
  const live = data?.find((d) => d.production)?.id;
  const shown = project.production?.id;
  useEffect(() => {
    if (data && live !== shown) onProductionMoved();
  }, [data, live, shown, onProductionMoved]);

  const act = (point: () => Promise<Deployment>) => async () => {
    setError(undefined);
    let settled = true;
    try {
      const to = await point();
      // Its server serves it at once, or builds it first and says in a moment what it serves meanwhile.
      settled = (to.moving_over ?? to.switching) === undefined;
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
    if (settled) reload();
    else reloadAndAgainIn(POINTED_MS);
  };
  // A project taken down serves nothing (decision 0089): no row offers an address that answers nothing.
  const addresses = servesAt(project.taken_down ? [] : (data ?? []));
  const another = (data?.filter((d) => d.status === "ready").length ?? 0) > 1;
  const moveFrom = (deployment: Deployment): RowProps["move"] => {
    if (deployment.production) {
      if (!another) return undefined;
      const back = act(() => call("projects.rollback", { name }));
      return { label: "Roll back", names: "Roll back", confirm: ROLLS_BACK, act: back };
    }
    if (deployment.status !== "ready") return undefined;
    const promote = () => call("deployments.promote", { name, id: deployment.id });
    const which = [deployment.branch, deployment.commit?.slice(0, 7), deployment.id].filter(Boolean).join(" ");
    return { label: "Promote", names: `Promote ${which}`, confirm: MOVES_PRODUCTION, act: act(promote) };
  };

  const autoDeployOff = project.auto_deploy === false;
  const heading = (
    <div className="flex min-w-0 flex-wrap items-center gap-2">
      <h2 id="deployments-heading" className="text-base font-semibold">
        Deployments
      </h2>
      {autoDeployOff ? (
        <span title="GitHub pushes do not deploy; use Deploy a branch">
          <Badge tone="neutral">Manual deploys</Badge>
        </span>
      ) : null}
    </div>
  );
  return (
    <section aria-labelledby="deployments-heading" className="grid min-w-0 grid-cols-1 gap-3 overflow-hidden">
      {/* A project taken down is refused every deploy (decision 0089): no button offers one. */}
      {project.taken_down ? (
        heading
      ) : (
        <Reveal heading={heading} action="Deploy a branch" openAtFirst={data?.length === 0}>
          {(done) => (
            <Card>
              {/* The least the form takes, there before its code: what stands below is not pushed down by it. */}
              <div className="min-h-43 sm:min-h-30">
                <DeployForm
                  name={name}
                  branch={project.production_branch}
                  onDeployed={() => {
                    reload();
                    done();
                  }}
                />
              </div>
            </Card>
          )}
        </Reveal>
      )}
      {error ? <Notice tone="error">{error}</Notice> : null}
      {data || list.error ? <Old of={going} what="This list is" above={[{ error }]} /> : null}
      {!data && !list.error ? <Coming what="deployments" slow={going.slow} /> : null}
      {data?.length === 0 ? (
        <Card>
          <p className="text-sm text-muted-foreground">
            No deployments yet. Deploy <span className="font-mono">{project.production_branch}</span> above — the build
            runs on your server and the live URL appears here.
          </p>
        </Card>
      ) : null}
      {data?.length ? (
        <ul
          aria-label="Deployments"
          className="min-w-0 divide-y divide-border overflow-hidden rounded-lg border border-border bg-card"
        >
          {data.map((deployment) => (
            <Row
              key={deployment.id}
              name={name}
              deployment={deployment}
              oldSince={isOld(going) ? going.at : undefined}
              address={addresses.get(deployment.id)}
              isPrivate={project.private}
              openBuildAtFirst={
                data.length === 1 && (deployment.status === "building" || deployment.status === "ready")
              }
              over={
                deployment.moving_over
                  ? movingOver(
                      [deployment.moving_over, ...(deployment.also_moving_over ?? [])],
                      data,
                      deployment.runs_on,
                    )
                  : undefined
              }
              jobs={deployment.production ? jobPaths : undefined}
              move={moveFrom(deployment)}
            />
          ))}
        </ul>
      ) : null}
    </section>
  );
}
