# 0194: a live run timeline from real progress

Date: 2026-12-21. Status: accepted. Adds to decisions 0053 (build logs) and 0042 (the dashboard).

## Question

A deploy or a server being made showed only a coarse status (`building`, `provisioning`). People could not see
which real phase was under way, whether a health wait was retrying, or how long the run had taken, without
reading the raw log. Fake percentages would lie; the timeline has to be driven by what the agent and the
control plane already know.

## Decision

- **Four deploy steps**, each a real agent phase: `clone` (git fetch or folder archive), `build` (commands),
  `health` (wait until the web process listens), `cutover` (publish upstreams / ready). Labels: Clone, Build,
  Health check, Cutover & TLS.
- **Four provision steps**, each a real server phase: `create` (droplet / machine), `install` (agent not yet
  online), `edge` (edge address when pending), `ready`. Labels: Create droplet, Install runtime, Connect edge,
  Ready.
- **Progress markers** in the build log: lines `weft:progress step=…` with optional `sub=…`, `retry=N
  reason=…`, and `done`. The domain parses them; the agent emits them beside the work they name. No marker,
  no advance: the UI never invents a percent.
- **Retries self-heal**: an active retry branch collapses when the step later completes; the step keeps
  `retry_count` for a ↻ N pill.
- **Coarse without events**: a deploy's timeline is built from revision status and `waits`; a server's from
  standing, address and edge pending. Fine events enrich the same shape later.
- **Wire**: `DeploymentView` and `ServerView` carry optional `timeline` (`TimelineView`), skipped when absent
  so existing clients stay valid.

## Held by

Domain tests of step mapping, retry collapse, failed terminal, elapsed words and `parse_progress_line`;
contract OpenAPI and TypeScript held to the new optional field; agent build and health paths emit the markers.
