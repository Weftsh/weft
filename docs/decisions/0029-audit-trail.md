# 0029: Every change is in the activity log, under who made it

Date: 2026-12-02. Status: accepted.

## Question

The PRD: "Every scaling action and its reason is in the activity log and audit trail." The activity log
(decision 0025) had the autoscaler's actions. A team also needs to see who changed what: who set a variable,
promoted a deployment, removed a member or destroyed a server. Where is that kept, and what does it hold?

## Decision

- **One log for both**: the activity log. The layer that sees every successful operation (decision 0028)
  writes each change into it under who made it: a member by their GitHub login, or "the operator's token".
  An entry names the operation and the path it acted on (`env.set /v1/projects/shop/env/API_KEY`).
- **Changes only**: reading (`GET`) is not written down, nor is a refused request. A dry run (`--dry-run`
  on a deploy or an env change) is written down as not done (`… (dry run, not done)`), so an agent trying
  things out still shows in the log. (Decision 0190 later wrote down refused requests, once a minute for each caller
  and operation, and the reads that hand out a secret.)
- **Never a value**: request bodies are not written, so a variable's value, a token or a password never
  reaches the log.
- **The autoscaler reads its own entries** (`ActivityStore::recent_by`), so a busy team's changes never push
  its last action out of sight of its cooldown.
- **Written on the side**: a log that cannot be written is reported in the control plane's output; the
  change itself stands.

## What this leaves for later

- Filtering the log (by person, by project) and keeping it for a set time.
- Agents' and servers' own actions (builds claimed, apps frozen) beside people's, if teams ask for them.
