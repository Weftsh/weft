# 0053: A build's output streams into its project's logs and is kept with its deployment

Date: 2026-12-03. Status: accepted.

## Question

Until now a build's output reached nobody while it ran, and a failed build kept only its last 20 lines, in its
deployment's `error`. The PRD wants "streaming logs" and "log retention in v1", and decision 0008 left "build
logs in the same stream" for later. Someone (or an agent) deploying wants to watch the build, and to read a failed
build's whole output afterwards, the start of it included. How, and where is it kept?

## Decision

- **Streamed as it is printed.** The agent's command runner writes every line a build command prints to the
  build's log on the server, `<data>/builds/<project>/<revision>.build.log`, after a `$ <command>` line naming it.
  The thread that sends the apps' output each second sends that file's new lines too, as the process `build`,
  redacted as any line is (the job's variables, decision 0008), and once more as the build ends, before its
  outcome is reported, so a build that has failed has its whole output in place.
- **In the project's stream**, so `weft logs --follow` shows a deploy from its first `npm install` line to the
  app's own output: one stream, as decision 0008 has it.
- **And kept with its deployment** (`weft_ports::LogStore::build_log`): the newest 2,000 lines of a build
  (`KEPT_BUILD_LINES`), for the 50 builds of a project written to last (`KEPT_BUILDS`), apart from the stream's
  5,000 lines, which an app's output soon turns over. A rebuild of the same deployment on another server
  (decision 0029) adds its lines after the first's. Read with `deployments.logs`
  (`weft deployments logs <project> <id>`, the MCP tool `get_build_log`, and "Build output" on the deployment's
  row in the dashboard, which follows it while it builds), all of it in one read.

## Why

The control plane already keeps the stream (decision 0008); keeping a build's lines a second time costs little,
and a failed build is the one whose output is needed after the stream has moved on. Writing to a file on the
server first means nothing is lost while the control plane is away: the lines are sent when it is back.

## Where this differs from the PRD

The PRD keeps heavy data on the customer's side ("summaries and health only" in the control plane; full logs
fetched from the customer's router over a short-lived signed URL). Like decision 0008, this keeps capped lines in
the control plane; the whole log stays on the server. The PRD's way needs a signed URL the router honours, and
is left for later with the stream's own move there.

## What this leaves for later

- The whole build log in the team's bucket beside the build, read over a signed URL.
- Following a build log alone (`weft deployments logs --follow`); `weft logs --follow` shows it today.
