# 204. The control plane's own log lines in PostHog

An operator who turns it on goes from an error in PostHog to the line that says why, by its request id, and no value, name
or output of a customer's is in what was sent (decisions 0252 and 0262). Start a PostHog stand-in, then the stack:

```sh
node tools/e2e/posthog.mjs 4712 /tmp/posthog.jsonl &                    # takes the key phc_e2e, refuses any other
export WEFT_POSTHOG_HOST=http://127.0.0.1:4712 WEFT_POSTHOG_KEY=phc_e2e
WEFT_POSTHOG_LOGS=1 WEFT_POSTHOG_LOGS_LEVEL=info tools/e2e/up.sh && source tools/e2e/env.sh
grep PostHog /tmp/weft-e2e/cp.log                                       # where the lines go, and from which level
$W projects create site --repo acme/site && $W deploy site
$W deploy site --branch no-such-branch                                  # its build fails, and the log says why
DB=postgres://weft@127.0.0.1:55432/postgres
psql $DB -c 'ALTER TABLE env_vars RENAME TO env_vars_away'              # the database fails for variables
$W env set site SECRET_WORD zebrafinch; $W env list site
psql $DB -c 'ALTER TABLE env_vars_away RENAME TO env_vars'; sleep 6
jq -c 'select(.event == "$exception") | .properties.request_id' /tmp/posthog.jsonl
jq -c 'select(.log) | [.log.body.stringValue, .log.attributes]' /tmp/posthog.jsonl
grep -c -e zebrafinch -e no-such-branch /tmp/posthog.jsonl              # 0
```

Each `$exception` has a line "a request failed" with its `request_id` and why, and the line "failed" of the build has no
reason. Then stop the stand-in and deploy again: `weft` answers as fast, and `cp.log` says within seconds, and at most once
a minute, how many lines were dropped and why. Start the control plane with `WEFT_POSTHOG_LOGS=0`, and no log line comes;
with `yes`, and it does not start.

Last run 24 December 2026: see below.

## Last run

- Date: 2026-12-24
- Flow: An operator has the control plane's own log lines in PostHog (decision 0262): the e2e stack on Postgres, its control plane given the PostHog stand-in and `WEFT_POSTHOG_LOGS=1 WEFT_POSTHOG_LOGS_LEVEL=info`. It said where the lines go and from which level, and named the host for both. The tables `env_vars` and `domains` renamed away, `weft env set site SECRET_WORD zebrafinch`, `weft env list site` and `weft domains add site www.zebrafinch.com` were each answered 503: three `$exception`s and three lines "a request failed", each pair under one `request_id`, the line with `error="variables are unavailable right now: error returned from database: relation [quoted] does not exist at line 1449"`, where the log has the table's name. A deploy of a branch that does not exist: the line "failed" came without why, which the log has. `zebrafinch` and the branch's name were in nothing the stand-in took. The stand-in stopped: the API answered in 8 to 12 ms, and the log said once "log lines were dropped, not sent to PostHog lines=3 why=the control plane's log lines were not taken: io: Connection refused (os error 111)". With another key it said the same with "PostHog answered 401", and that line was not sent. With `WEFT_POSTHOG_LOGS=0` nothing came. `yes`, `1` without a key and the level `debug` each stopped the start, naming the setting
- Result: Pass
