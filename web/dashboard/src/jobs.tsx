"use client";

// A project's background jobs (decision 0057), newest first, as `weft jobs list` shows them: where each stands, when it
// is next due, how its last delivery went, how many deliveries it has had and its size. Never its payload, which is
// the app's data. The tab is offered once a project has queued a job, so it never shows nothing.

import type { Job, Project } from "@weft/sdk";
import { Badge, Words } from "@weft/ui";

import { jobSaid } from "./job-words.ts";
import { NotRead } from "./old-answer.tsx";
import { useOperation } from "./use-operation.ts";
import { at } from "./when.ts";

/** A short detail ("14 bytes", "0 of 5 deliveries") kept on one line; a long one (why no answer came) wraps. Each dot
 * is held to the word before it the same way, so a wrapped line never starts with one. */
function whole(detail: string): string {
  return detail.length <= 24 ? detail.replaceAll(" ", "\u00a0") : detail;
}

function Row({ job }: { job: Job }) {
  const said = jobSaid(job);
  return (
    <li className="grid gap-1 px-4 py-3">
      <div className="flex items-start justify-between gap-3">
        <span className="min-w-0 break-all font-mono text-sm" title={`${job.id}, queued ${at(job.created_at)}`}>
          {job.path}
        </span>
        <Badge tone={said.tone}>{said.state}</Badge>
      </div>
      <p className="text-sm text-muted-foreground">{said.details.map(whole).join("\u00a0· ")}</p>
    </li>
  );
}

export function Jobs({ project }: { project: Project }) {
  const list = useOperation("jobs.list", { name: project.name });
  const jobs = list.data?.jobs;
  return (
    <section aria-labelledby="jobs-heading" className="grid gap-3">
      <h2 id="jobs-heading" className="text-base font-semibold">
        Jobs
      </h2>
      <p className="text-sm text-muted-foreground">
        Work {project.name} left for later. Weft sends each to its path on production, and again, waiting longer each
        time, until the app answers that it is done (2xx).
      </p>
      <NotRead read={list} what="the jobs" />
      {!jobs && !list.error ? (
        <p aria-busy="true" className="text-sm text-muted-foreground">
          Loading jobs…
        </p>
      ) : null}
      {jobs?.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          <Words
            text={`No jobs yet. Queue one with \`weft jobs enqueue ${project.name} --path /api/email\`, or from the app with its \`WEFT_TOKEN\`.`}
          />
        </p>
      ) : null}
      {jobs?.length ? (
        <ul aria-label="Jobs" className="divide-y divide-border rounded-lg border border-border bg-card">
          {jobs.map((job) => (
            <Row key={job.id} job={job} />
          ))}
        </ul>
      ) : null}
    </section>
  );
}
