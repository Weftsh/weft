# 36. Background jobs

With `up.sh`'s stack and shop's repository as `repos.sh` writes it (its server logs each job's id, attempt, user agent
and whether it came with the app's own key, and answers `/api/fail` with 500):

```sh
$W deploy shop && ready shop
$W jobs enqueue shop --path /api/email --payload '{"to":"ada"}'   # done within a quarter of a second
$W logs shop | grep -E "job|/api/email"     # "job  POST /api/email answered 200 in 7 ms (job bgj_…, attempt 1)"
                                            # and the app's "job bgj_… attempt 1 as weft-jobs/1.0 with its own key"
$W jobs enqueue shop --path /api/fail --attempts 2   # answered 500; again 11 s later; then dead, 2 of 2
$W jobs enqueue shop --path /api/later --delay 20    # waiting, 0 of 5; done 20 s after it was queued
$W jobs list shop                           # each one's state, deliveries, size and last answer
```

Then as the app, inside its container (`runc --root $E/data-a/containers/state exec <shop's container> node -e ...`),
with only what it was given (`WEFT_API_URL`, `WEFT_PROJECT` and `WEFT_TOKEN`, here
`wak1.team_default.shop.production.<signature>`): `POST /v1/projects/shop/jobs` 200, delivered within a second;
counter's jobs 403 "an app's key (WEFT_TOKEN) is shop's: it may not act for another project"; a deploy and
`GET /v1/projects/shop/env/values/production` 403 "an app's key (WEFT_TOKEN) may only queue background jobs for its own
project". `weft activity` lists every `jobs.enqueue` of the operator's token and none of the app's.

shop's firewall let in only 198.51.100.0/24 (flow 35), so this machine was refused (403) and its jobs were still
delivered, with the server's own key. counter's production, frozen, was woken by a job: "answered 200 in 408 ms", the
app's start in the logs beside it. The agent started by `up.sh` delivered the five jobs left waiting from the run
before within its first seconds.

Signed in as octocat, shop's page had a Jobs tab between Metrics and Access (a project that has queued no job has
none), listing the ten jobs newest first: each path with "Done" or "Dead" beside it, then how its last delivery went,
how many deliveries it had and its payload's size ("answered 500, 21 minutes ago · 2 deliveries"), never the payload.
Looked at at 1280 and 390 px wide: nothing scrolls sideways. On a phone " · 14 bytes" first wrapped onto a line of its
own starting with the dot, then split between "14" and "bytes"; each short detail is now kept whole and each dot held
to the word before it. Last run 4 December 2026.

Again on 5 December 2026, on a production that asks people to sign in: `acme/hook` (a Python server that prints each
POST) deployed on srv_nx, `weft access protect-production hook on`, then `weft jobs enqueue hook --path /api/email
--payload '{"to":"ada"}'`. A visitor's request got 401 ("This site is open to people who sign in with GitHub"); the
job was done after one delivery ("answered 200"), the app printed `job /api/email from weft-jobs/1.0 payload
{"to":"ada"}`, and the access log counted "allowed this server's own request (a cron or a background job) from
127.0.0.1". Before the fix, the router's sign-in gate refused the server's own requests (found reading the router;
`jobs.feature` and `crons.feature` each failed for it first).

## Last run

- Date: 2026-12-05
- Flow: Background jobs: a job queued with `weft jobs enqueue` done in 246 ms, the CLI's round trips included, its delivery a line in `weft logs` and the app sent it as `weft-jobs/1.0` with its own key; one the app fails retried after 10 s and dead after its two attempts; one delayed 20 s delivered at 20 s; one queued by the app from inside its container with `WEFT_TOKEN`, which the API refused for another project, a deploy and the variables; past a firewall that refuses this machine; a frozen production woken by one (200 in 408 ms); the app's own enqueue kept out of `weft activity`; the dashboard's Jobs tab, there once a project has queued one; on a production that asks people to sign in, the job still delivered and counted as the server's own request
- Result: Pass (decision 0057), after two fixes: details wrapping badly on a phone, and the sign-in gate refusing the server's own requests
