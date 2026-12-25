# 161. Every job has a span and a telemetry event

A job's lines, on the control plane and the server, are found by its id, and its end reaches product analytics
(decision 0172). Start a PostHog stand-in, then the stack with the control plane pointed at it:

```sh
node tools/e2e/posthog.mjs 4712 /tmp/weft-e2e/posthog.jsonl &       # takes the key phc_e2e, refuses any other
WEFT_POSTHOG_HOST=http://127.0.0.1:4712 WEFT_POSTHOG_KEY=phc_e2e tools/e2e/up.sh && source tools/e2e/env.sh
$W projects create site --repo acme/site && $W deploy site
$W deploy site --branch no-such-branch                                 # fails: the branch is not there
$W run site "sleep 8; echo after the pause" &                          # pause the agent (kill -STOP) once it says
                                                                       # "taken", then kill -CONT it after 30 s
grep 'job{' /tmp/weft-e2e/cp.log /tmp/weft-e2e/agent-a.log
jq -c 'select(.event == "job.finished")' /tmp/weft-e2e/posthog.jsonl
```

Read each job's lines under its span on both sides: queued, handed to the server, how it ended, then its
`job.finished` with kind, outcome, attempts and seconds; the agent's "taken" and how it ended, and for the paused run
"not reported: the lease was lost". Each `job.finished` reaches the stand-in once, under the project's team, without
why a job failed.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: Every job has a span and a telemetry event (decision 0172): on `up.sh`'s stack on this build, its control plane given the PostHog stand-in (`tools/e2e/posthog.mjs` on :4712, `WEFT_POSTHOG_KEY=phc_e2e`). site deployed: the control plane's log read `INFO job{id=job_v4j4vmms9mhqfys0 kind="build" key=build:rev_hgprhhdz6vneftf9 project=prj_xpg87mmh5p2xx9r0 revision=rev_hgprhhdz6vneftf9}: queued`, then "handed to the server server=srv_a attempt=1", "succeeded" and `event="job.finished" kind="build" outcome="succeeded" attempts=1 seconds=0`, and the agent's, in the same job's span, "taken lease_seconds=30" and "succeeded". A deploy of a branch that does not exist: "failed" with why on both sides, and `outcome="failed"`. `weft run site` the same with `kind="run"`. The agent paused (SIGSTOP) once it had said "taken" for a `weft run` of `sleep 8`: 30 s later the control plane wrote "stopped_responding reason=the server stopped responding on every attempt" and `outcome="stopped_responding" attempts=1 seconds=30`, and, resumed, the agent "succeeded (not reported: the lease was lost)". Paused before it had read its claim, the agent never took the job, and the control plane ended it the same way. PostHog's stand-in took each `job.finished`, under `team_default`, with attempts, kind, outcome, project and seconds, strings as every Weft event's properties are, and no reason. Lines carry no time and no colour. The agent's line for a renewal refused said the job had gone to another server, where it may only have run out: after a fix it says the control plane no longer holds the job for this server
- Result: Pass, after a fix
