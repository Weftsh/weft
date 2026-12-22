# 0080: What's running

Date: 2026-12-05. Status: accepted.

## Question

The PRD's "Design principles" keep one noun, a project: "a repo deploys as one project; a read-only 'What's running'
list shows the site, functions, workers, cron jobs and background jobs we detected." Until now a deployment said how
its build went and what its configuration asked for that Weft did not do, but not what it runs: the control plane
never reads a repository, so it did not know. Where does the list come from, and who sees it?

## Decision

- **The server that builds a deployment says what it runs**, in its report on the build (`running`), from the deploy
  spec the build followed (`weft_domain::Running::of`): its site, its functions, its other processes and its crons.
  The site is the image a Dockerfile builds, else a build output's routes, files and functions (`.vercel/output`),
  else the web process (the framework's own server, or a Procfile's or platform.json's `web`), else the build's files,
  which the router serves from the output directory. Functions are a build output's, by path; a framework that runs as
  its own server (Next.js, decision 0075) serves its routes from that server, and lists none.
  Changed 21 December 2026: one that answers no visitors (only workers or crons, decision 0206) says so, as `no_site`
  beside its site, left out for every other; the CLI and the dashboard then say what runs and no longer that the router
  serves its files.
- **The control plane keeps it on the deployment** once the build is ready (`Deployments::describe`), only from a
  report the build's lease holder made, as every report is taken. A build that failed or was skipped runs nothing and
  says nothing of what it would have run. What an agent says is held to what a deployment keeps: 200 of each list, 300
  characters of each name, command and path. A build made again on another server (decision 0048) says the same, and
  replaces it with the same.
- **Every surface shows it**: `running` on each deployment in the API (`deployments.list`), and so in the MCP tools;
  `weft deployments list` prints a `runs:` line under a deployment for each thing it runs; the dashboard says it in
  one line on each deployment's row ("Runs a web process, 1 worker and 1 cron job"), each thing with its command a
  click away.
- **Background jobs are not in it**: they are what the app queues while it runs (decision 0057), not what its build
  found, and `jobs.list` lists them. The dashboard adds them to production's row alone, by the paths they go to, with
  the way to its Jobs tab, so the one list a person reads names all five things the PRD lists.
- Kept in Postgres as JSON in the domain's own shape, in a column of its own (migration 45); empty for a deployment
  built before.

## Why

- Only the server that built a deployment has read its configuration and its build's output, and the deploy spec
  already says exactly what it starts: the list is that, not a second guess.
- A report is the one message every build ends with, already checked against its lease, so the list cannot come from
  a server that no longer holds the build.
- Kept by its own call rather than with the build's status, so no report already in flight, and no older agent that
  does not send it, changes how a build ends.
