# 0095: Crons that run a command, in a one-off container on production's server

Date: 2026-12-06. Status: accepted; what an agent that cannot reach the control plane runs changed by decision 0177.

## Question

The PRD, "Workloads and Vercel parity": "Cron jobs: Schedules from vercel.json, platform.json or a Procfile run as
one-off containers." "Lessons from Heroku": "One tiny file names processes (web, worker, cron)."

Decision 0012 made a cron a GET to a path of the running app, which is what `vercel.json`'s crons are, and left
"schedules for worker commands (platform.json, Procfile)" for later; decision 0061 left `command` crons out of
platform.json. `weft run` (decision 0083) runs a command once, by hand, in a throwaway copy of a deployment's build
with its variables. How does a schedule run a command, how is it written in platform.json and in a Procfile, and
what happens when one is still running at its next time?

## Decision

- **platform.json** takes a cron with `command` in place of `path`: `{ "command": "node scripts/nightly.js",
  "schedule": "0 3 * * *" }`. Each cron has exactly one of the two; a cron with both or neither stops the deploy,
  saying so. `vercel.json`'s crons stay paths, as Vercel's are.
- **A Procfile** (and platform.json's `processes`, which follow its rules) names a cron as Piku does: a process whose
  name starts with `cron` (`cron`, `cron-nightly`, `cron2`) and whose command starts with five cron fields is a cron
  job, those five fields its schedule and the rest its command: `cron-nightly: 0 3 * * * node scripts/nightly.js`. A
  `cron` process whose command does not start with a schedule (a first word of anything but digits, `*`, `/`, `,` and
  `-`) stays a worker, as before, so a clock process named `cron` keeps running. A schedule Weft cannot read, or one
  with no command after it, stops the deploy with the line it is on.
- **Where it runs.** On the server that serves production, as a path cron is called (decision 0012), by the same
  once-a-minute check and watermark: at most once a minute per server, never for a preview, and a server that was down
  runs a missed one once when it is back. It does not go through the control plane, but since decision 0177 it runs
  only from a routing table fetched in the same check: while the control plane is down, a missed run is run once
  when it is back.
- **How it runs.** As `weft run` runs a command: `sh -c` in a throwaway copy of production's build, in a container of
  its own where builds run in one, with the variables production runs with as its server kept them and the server's
  public identity key, no `PORT`, held to a build's limits and time limit; an app built from a Dockerfile runs it in a
  copy of its image's filesystem with the image's own shell. What it changes on disk goes with the copy. It runs on a
  thread of its own beside the agent's jobs, as a path cron's call does.
- **What it says.** Its output goes to the project's logs as the process `cron`, redacted with the app's variables,
  as it prints it: the command, what it printed, then how it ended (`exited with code 0 after 2 s`, `exited with code
  3 after 1 s`, `ran out of time after 15 minutes and was stopped`, or why it could not start).
- **Never two at once.** A command cron whose last run on this server is still going when its time comes round is not
  started again; the logs say it was skipped and why. Kubernetes calls this `concurrencyPolicy: Forbid`. A command
  that takes longer than its schedule's gap runs at the first time after it ends.

`specs/tla/CronFiring.tla` already holds what a command cron needs from the schedule (at most once per server, only
where production is, a settled production fires); running a command in place of a call changes nothing it models.
That a run is never started while the last is going is one agent's lock, held to by a test.

## Why

- `weft run` already makes a sandboxed, throwaway, variable-carrying run of a deployment's build on the server that
  has it: a cron's command is that run on a schedule, with no new job type, queue or control-plane timer.
- Keeping the agent's check means one place decides when a cron is due, for paths and commands alike, and crons keep
  their promise to run while the control plane is down.
- Piku's Procfile convention is the closest thing to a standard for a cron in a Procfile, and it reads as one: the
  schedule beside the command, on the line that names the process.
- Skipping an overlapping run keeps a slow job from piling copies of itself on a server that also serves apps.

## What this gives up

- Exactly once across servers, as decision 0012 does: in the minute production moves to another server, both can run
  the same cron. Heroku Scheduler and Vercel make no stronger promise; a command cron should be safe to run twice, and
  if exactly once is ever needed, a cron becomes a job in the queue with a key per scheduled minute.
- A run that cannot start (the server no longer has the build, an image with no `/bin/sh`) is not tried again: the
  logs say why, and its next time is its next chance.
- A run the agent's own stop cuts short (an update, a restart) is not finished or tried again: its container is
  removed as the next agent's runner starts, and what it left in `<data>/runs` as the next agent starts.
