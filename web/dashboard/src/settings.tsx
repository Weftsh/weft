"use client";

// A project's Settings tab, in the Access tab's lines, under four headings.
// - Deploys: which branch deploys to production (decision 0065), whether GitHub pushes deploy at all (auto-deploy.tsx,
//   decision 0203), and whether branch previews deploy on push (branch-previews.tsx).
// - Build: where in its repository the project lives (Vercel's Root Directory). What a build runs comes from
//   vercel.json in that folder, or the framework Weft finds there, and the project's own build settings fill what
//   vercel.json leaves unset (decision 0098, build-settings.tsx); each deploy lists what it did not apply. Then whether
//   a Dockerfile runs as a worker only (worker-only.tsx, decision 0206).
// - Running: when the project's apps freeze once nobody opens them, changed at once (freeze.tsx), how much memory
//   they get from their next deploy (decision 0257, memory.tsx), and production's own key, rotated when it leaked
//   (decision 0187, production-key.tsx).
// - Alerts: uptime mail's mute, recovery, delay and deploy-pause (decision 0197, uptime-alerts.tsx).
// Then, each in a box of its own, the project is stopped, or started again (decision 1829, stop-project.tsx), and, last,
// deleted, after typing its name, as `weft projects delete` does (decision 0193, delete-project.tsx).

import { call, type Project } from "@weft/sdk";
import { Words } from "@weft/ui";
import { useId, type ReactNode } from "react";

import { AutoDeploy } from "./auto-deploy.tsx";
import { BranchPreviews } from "./branch-previews.tsx";
import { BuildSettings } from "./build-settings.tsx";
import { buildsWith } from "./build-words.ts";
import { FreezeSettings } from "./freeze.tsx";
import { freezes } from "./freeze-words.ts";
import { DeleteProject } from "./delete-project.tsx";
import { MemorySettings } from "./memory.tsx";
import { memoryLine, olderAgents } from "./memory-words.ts";
import { ProductionKey } from "./production-key.tsx";
import { Setting } from "./setting.tsx";
import { SettingField } from "./setting-field.tsx";
import { StopProject } from "./stop-project.tsx";
import { UptimeAlertSettings } from "./uptime-alerts.tsx";
import { WorkerOnly } from "./worker-only.tsx";

function RootDirectory({ project, onSaved }: { project: Project; onSaved: () => void }) {
  async function save(value: string) {
    const updated = await call("projects.update", { name: project.name, root_directory: value });
    // As the API keeps it: `apps/web/` is saved as `apps/web`, and `/` as the repository's root.
    const where = updated.root_directory ? `\`${updated.root_directory}\`` : "the repository's root";
    return {
      value: updated.root_directory ?? "",
      words: `Saved: ${project.name} builds from ${where} from its next deploy.`,
    };
  }
  return (
    <SettingField
      name="root_directory"
      label="Root directory"
      value={project.root_directory ?? ""}
      placeholder="apps/web"
      description={`The folder in \`${project.repo}\` the app lives in; empty for the repository's root.`}
      consequence={`${project.name} is built from the folder, production too, from its next deploy.`}
      save={save}
      onSaved={onSaved}
    />
  );
}

function ProductionBranch({ project, onSaved }: { project: Project; onSaved: () => void }) {
  async function save(value: string) {
    const updated = await call("projects.update", { name: project.name, production_branch: value });
    const branch = updated.production_branch;
    return {
      value: branch,
      words: `Saved: the next deploy of \`${branch}\` goes to production. Production serves what it serves until then.`,
    };
  }
  return (
    <SettingField
      name="production_branch"
      label="Production branch"
      value={project.production_branch}
      placeholder="main"
      description="Its deploys go to production; every other branch deploys a preview of its own."
      consequence={`${project.name}'s production is deployed from the branch from now on.`}
      save={save}
      onSaved={onSaved}
    />
  );
}

const BOX = "divide-y divide-border rounded-lg border border-border bg-card";

/** Settings that belong together, under their heading. Each group has a row that is always there. */
function Group({ heading, children }: { heading: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="grid gap-3">
      <h2 id={id} className="text-base font-semibold">
        {heading}
      </h2>
      <ul aria-labelledby={id} className={BOX}>
        {children}
      </ul>
    </section>
  );
}

export function Settings({ project, onChanged }: { project: Project; onChanged: () => void }) {
  const root = project.root_directory;
  const branchPreviews = project.branch_previews_enabled !== false;
  const autoDeploy = project.auto_deploy !== false;
  const workerOnly = project.worker_only === true;
  return (
    <div className="grid gap-8">
      <Group heading="Deploys">
        <Setting
          label="Production branch"
          state={<Words text={`\`${project.production_branch}\``} />}
          change={{ words: "Change", name: "Change the production branch" }}
        >
          <ProductionBranch project={project} onSaved={onChanged} />
        </Setting>
        <Setting
          label="Auto-deploy"
          state={
            <Words
              text={
                autoDeploy
                  ? "On: GitHub pushes deploy automatically."
                  : "Off: pushes do nothing; deploy a branch or commit by hand."
              }
            />
          }
          action={<AutoDeploy project={project} onChanged={onChanged} />}
        />
        <Setting
          label="Branch previews"
          state={
            <Words
              text={
                branchPreviews
                  ? "On: every other branch gets a preview on push."
                  : `Off: only \`${project.production_branch}\` deploys on push.`
              }
            />
          }
          action={<BranchPreviews project={project} onChanged={onChanged} />}
        />
      </Group>
      <Group heading="Build">
        <Setting
          label="Root directory"
          state={<Words text={root ? `\`${root}\`` : "The repository's root"} />}
          change={{ words: "Change", name: "Change the root directory" }}
        >
          <RootDirectory project={project} onSaved={onChanged} />
        </Setting>
        <Setting
          label="Builds with"
          state={<Words text={buildsWith(project.build)} />}
          change={{ words: "Change", name: "Change the build settings" }}
        >
          <BuildSettings project={project} onSaved={onChanged} />
        </Setting>
        <Setting
          label="Worker-only"
          state={
            <Words
              text={
                workerOnly
                  ? "On: the next Dockerfile deploy is a background worker with no HTTP PORT."
                  : "Off: a Dockerfile deploy is a web process that listens on PORT."
              }
            />
          }
          action={<WorkerOnly project={project} onChanged={onChanged} />}
        />
      </Group>
      <Group heading="Running">
        {project.freeze ? (
          <Setting
            label="Freezes"
            state={freezes(project.freeze)}
            change={{ words: "Change", name: "Change when apps freeze" }}
          >
            <FreezeSettings project={project} freeze={project.freeze} onSaved={onChanged} />
          </Setting>
        ) : null}
        {project.memory ? (
          <Setting
            label="Memory"
            state={
              <>
                <p>{memoryLine(project.memory)}</p>
                <p className="whitespace-pre-line">{olderAgents(project.memory)}</p>
              </>
            }
            change={{ words: "Change", name: "Change the memory" }}
          >
            <MemorySettings project={project} memory={project.memory} onSaved={onChanged} />
          </Setting>
        ) : null}
        <ProductionKey project={project} onChanged={onChanged} />
      </Group>
      <Group heading="Alerts">
        <UptimeAlertSettings project={project} onChanged={onChanged} />
      </Group>
      <ul className={BOX}>
        <StopProject project={project} onChanged={onChanged} />
      </ul>
      <ul className={BOX}>
        <DeleteProject project={project} />
      </ul>
    </div>
  );
}
