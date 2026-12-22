# 0206: A Dockerfile project can run as a worker only

Date: 2026-12-21. Status: accepted. Extends decision 0077 (apps from a Dockerfile).

## Question

Real production apps often run only a background worker from a Dockerfile (BullMQ, Sidekiq, Celery, a
cron loop): they never bind an HTTP `PORT`. Decision 0077 made every Dockerfile one web process and deferred
"a worker from a Dockerfile". How does a project opt a Dockerfile deploy into a worker, so the agent does not
wait sixty seconds for a port that will never open?

## Decision

- **Each project has `worker_only` (boolean, default `false`)** for new and existing projects. When it is on and
  the next deploy builds from a Dockerfile, that build's one process is a `worker` service
  (`ServiceKind::Worker`), not `web`. When it is off, behaviour is unchanged from decision 0077: one `web`
  process that must listen on `$PORT`.
- **The setting applies from the next deploy**, as build settings and the production branch do: a claim carries
  the project's current `worker_only` into the build. Turning it on or off does not rewrite a revision already
  built.
- **Startup matches every other worker.** The agent starts the image process in its filesystem and network (as
  0077), picks a loopback port so pasta can join that network, and does **not** wait for an HTTP listen or publish
  an upstream. It fails the start if the process exits during a short settle window (the same crash-on-start
  signal a web process gets when it dies before listening). Procfile / `platform.json` workers keep the same
  path.
- **No HTTP surface, no false uptime.** An app with no web process already never freezes (decision 0097 /
  `app_states`). Uptime probes skip a project whose `worker_only` is on, so production is not mailed "down" for
  a 503 on a hostname nothing serves. Custom domains and the production URL remain on the project for naming;
  visitors still get the router's "no app" answer until a later deploy adds a web process again.
  Changed 21 December 2026: the router worked out for itself which folder a deploy's address serves, and had no answer of
  its own for one with no web process. What a deploy serves is now one decision in the domain (`DeploySpec::serves`, `crates/domain/src/serves.rs`)
  that the router and "what's running" both follow: a deploy that runs only workers, or whose configuration is a
  Dockerfile or a Procfile with no `web`, serves nothing, and its address answers 404, "No app is deployed at" that
  host, by every method. Its own redirects still answer. The checkout itself is served only for a repository that is
  nothing but files, or whose configuration names the project's own folder (`"outputDirectory": "."`), which is how a
  site is kept beside a worker. The router decides on each request, so a deployment already made is held to it once its
  server has this release.
  Changed 22 December 2026: a cron that runs a command (decision 0095) runs a program of the repository's own, as a
  worker does, so a repository with one and no process is not nothing but files: it serves nothing unless it names its
  folder. A cron that asks for a path runs nothing itself, and a site with one is served as before.
- **Surfaces.** Settings, CLI (`--worker-only on|off`), and `projects.update` / `ProjectView` use the same
  `on`/`off` shape as auto-deploy and branch previews. `weft projects get`, deployments' "what runs", and the
  dashboard Settings row say when a project is worker-only.

## Why

- One boolean on the project is the smallest change that fits existing per-project toggles (0203, 0080) and
  leaves Procfile / `platform.json` free to name both web and worker processes when a repository has both.
- Encoding the kind only in the deploy spec at build time keeps the agent and router on the rules they already
  have for `ServiceKind::Worker`, instead of a second Dockerfile-specific start path.

## Consequences

- Decision 0077's "one Dockerfile is one web process" and "a worker from a Dockerfile … not part of v1" no
  longer hold for projects that turn `worker_only` on; the default remains web.
- Docker Compose and a Dockerfile `HEALTHCHECK` stay out of scope.
