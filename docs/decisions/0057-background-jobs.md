# 0057: Background jobs: queued in the control plane, POSTed to production by its server, retried until it says yes

Date: 2026-12-03. Status: accepted.

## Question

The PRD's workloads table promises "Background jobs: Jobs API with retries, queued in Postgres; durable multi-step
workflows later", for v1. How does an app queue a job, and with what credential? Which process runs it, and how does
it reach that process? What counts as done, what is retried and how often, and what can go wrong when agents crash,
lose the network or answer late?

## Decision

- **A job is a request Weft makes to the app later**: a path on the project's production and a payload, POSTed
  there once it is due and again until the app answers 2xx. Any framework already has a way to answer a POST, so a
  job needs no worker process, no SDK in the app and no new way to run code: the handler is a route like any other.
  A job is queued with `jobs.enqueue` (`POST /v1/projects/{name}/jobs`, `weft jobs enqueue`, the MCP tool
  `enqueue_job`): `path` (from `/`, at most 1,024 characters, no spaces or control characters), `payload` (the body,
  at most 64 KiB: JSON text from the CLI and MCP, or any JSON value in an API body, sent as its JSON text), `delay`
  (seconds before the first delivery, at most 30 days) and `attempts` (1 to 10, 5 by default). An idempotency key
  (decision 0031) makes a retried enqueue one job. `jobs.list` (`weft jobs list`) shows a project's latest hundred:
  where each stands, its attempts, when it is next due and how its last delivery went. A payload is not listed, only
  its size: it is the app's data, and listing is open to a token that reads previews alone.
- **Queued in the control plane's store**, in Postgres when it has one (a table claimed with `FOR UPDATE SKIP
  LOCKED`), in memory otherwise, behind a port with one contract suite for both. At most 10,000 jobs wait per
  project; one more is refused, so a loop in an app cannot fill the database.
- **Delivered by the server that runs production.** The agent of the server production is placed on (decision
  0034's placement) claims due jobs, up to eight at a time, with a held claim like its builds' (decision 0043),
  woken when a job is queued and when the next one comes due. It POSTs each to the router on its own server, as
  its crons do (decision 0021): with the production host, the server's own key (so a firewall that lets in only an
  office, or a production that asks people to sign in, still lets the server's own requests through, decision 0056), `content-type: application/json` when the
  payload is JSON, `user-agent: weft-jobs/1.0`, `x-weft-job-id`, `x-weft-job-attempt`, and `authorization: Bearer
  <WEFT_TOKEN>` with the app's own key, which the app compares with its `WEFT_TOKEN` to know the request is Weft's,
  as Vercel's crons send `CRON_SECRET`. A frozen production wakes for it as for any request. The agent asks
  `POST /v1/agent/deliveries/claim` for as many as it has room for and reports each attempt to
  `POST /v1/agent/deliveries/{id}/report`, whatever came of it; the control plane hands it the app's key with each
  job, so the agent reads no app's variables to make one. A claim hands over only the jobs of the team's projects
  whose production is placed on the server asking and serves a deployment: until one is live, its jobs wait with all
  their attempts and take none of the server's 8 places (#1898). A report is taken only from the server holding the
  delivery. Each delivery is a line in the project's logs, as process `job`: `POST /api/email answered 200 in 12 ms
  (job bgj_…, attempt 1)`, or why no answer came. Deliveries under way when the agent stops are cut off, and tried
  again once their lease runs out.
- **Done is a 2xx within 300 seconds.** Anything else (another status, no answer in time, no connection) is a failed
  attempt, and the job waits 10 seconds, then a minute, 5 minutes, 30 minutes, then 2 hours before each further
  attempt; the last attempt's failure makes it **dead**, with that answer kept. A delivery is leased for 330 seconds:
  a lease that runs out with no report (the agent crashed, or lost the network) counts as a failed attempt, and the
  job waits out its backoff as after any other. The store takes a report only for the attempt it holds, and takes it
  even after that lease ran out until another delivery has been handed the job, so a slow answer spares a second
  delivery and a late one never overrides its successor (`specs/tla/BackgroundJobs.tla`). Deliveries are therefore
  **at least once**: a handler slower than its lease can run beside its successor, and an app that must not do a
  job twice notes `x-weft-job-id`.
- **Production's alone.** Jobs run where production runs, with production's variables. A preview's code cannot
  queue them: a preview's key is refused, with why. Queuing from previews, each delivered to its own branch, is later.
- **An app has a key of its own: `WEFT_TOKEN`.** Every build and app is given `WEFT_TOKEN`, `WEFT_API_URL` (the control
  plane's public address) and `WEFT_PROJECT` with its variables, the names the CLI reads, so `weft jobs enqueue` run
  by the app needs nothing more (`WEFT_*` names are the platform's, decision 0006).
  The key names its team, project and environment, signed with HMAC-SHA256 under a key derived from
  `WEFT_SECRET_KEY` for this one purpose, as servers' keys are (decision 0041): `wak1.<team>.<project>.<environment>.<signature>`.
  Checking it is a signature check, with no lookup. It is the same for every build of an environment, so a revision
  rolled back to keeps working, and it never reaches the bucket (revision variables never do). It may queue jobs for
  its own project from production, and nothing else: every other operation, and every other project's, is `403`.
  It acts in its team: a project of the same name in another team is not its project. Its requests are the app's
  traffic, not changes to the team's setup: neither the audit trail (decision 0029) nor analytics hear of them,
  however many it sends; a person's or an agent token's enqueue is written down like any other write. `weft jobs` reads
  `WEFT_PROJECT` for a project left unnamed, before the folder's link.
- **Kept for a while**: a done job for 7 days and a dead one for 30, then dropped, so the table stays the size of a
  week's work.

## Why

POSTing a job to a route reuses everything an app already has: its routes, its variables, its logs, its firewall,
freeze and wake, rollbacks. A worker process polling a queue would need a client library per language, a credential
to the database, and a process that runs while there is nothing to do, which is what freezing exists to avoid. The
agent of production's server is the one process sure to reach it, and its held claim makes a queued job's delivery a
matter of milliseconds without a poll. Exponential backoff with a cap on attempts is what every queue does: an app
that is down for a deploy gets its jobs a moment later, and a broken handler stops being hit within a few hours.

Retries, leases and late reports are where a queue loses or doubles work, so the model came first: three naive
control planes each break one of its claims (a report from any delivery, retries without a limit, retries before the
backoff), and the store's rules are the model's.

## Where this differs from the PRD

- The PRD's "Jobs API with retries, queued in Postgres" is this. "Durable multi-step workflows" are later.
- Jobs run in production only; a preview's code cannot queue them.
- An app's key cannot be revoked on its own yet: like a server's key, it changes only with `WEFT_SECRET_KEY`, which
  changes every key. (Since decision 0176, a change of `WEFT_SECRET_KEY` gives each app its new key with its next
  deploy, the old one accepted until the change ends. Since decision 0187, production's key is rotated alone with
  `weft app-key rotate`.)

## What this leaves for later

- Queuing from previews, delivered to the branch's preview.
- Retrying a dead job by hand, cancelling a waiting one, a payload shown on request, schedules per job.
- Workflows: steps that each run once, with their results kept between them.
