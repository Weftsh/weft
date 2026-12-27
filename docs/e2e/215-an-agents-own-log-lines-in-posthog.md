# 215. An agent's and a router's own log lines in PostHog

A team switches a server on, and why a deploy went wrong there is in the operator's PostHog by the job's id, without what the
build, the branch or the repository is called (decision 0939). Start the PostHog stand-in, then the stack:

```sh
node tools/e2e/posthog.mjs 4712 /tmp/posthog.jsonl &
export WEFT_POSTHOG_HOST=http://127.0.0.1:4712 WEFT_POSTHOG_KEY=phc_e2e
WEFT_POSTHOG_LOGS=1 WEFT_POSTHOG_LOGS_LEVEL=info tools/e2e/up.sh && source tools/e2e/env.sh
$W projects create shop --repo acme/shop
$W deploy shop --branch no-such-branch; sleep 10                        # fails while the server is off
grep -c weft-agent /tmp/posthog.jsonl                                   # 0
$W servers weft-logs srv_a on                                           # says what is sent, what is not, and to whom
$W deploy shop --branch no-such-branch; sleep 10; $W deploy shop; sleep 10
grep weft-agent /tmp/posthog.jsonl | jq -c '[.log.body.stringValue, .log.attributes]'
grep weft-agent /tmp/posthog.jsonl | grep -c -e no-such-branch -e acme  # 0
```

The two jobs since the switch each have "taken" and how they ended, with `id`, `kind`, `project` and `revision`; the job
before it has none. `agent-a.log` has why the build failed.

Then a control plane that takes a batch and never answers it: a proxy before `:4700` that passes every call on but
`POST /v1/agent/weft-lines`, which it holds, and the agent started again with `WEFT_CONTROL_PLANE` at that proxy. Time
`$W deploy shop`, a request's line in `$W logs shop`, and a frozen app's first request, with the server `off` and then `on`: the
same. `agent-a.log` says how many lines were dropped and why, at most once a minute.

**The router's lines** go through the same agent (issue #269). With the server on, stop shop's process and ask for it at once
through the router; then switch the server off:

```sh
D=$WEFT_E2E/data-a; ls -l $D/lines.sock                                  # srw-------: there because the server is on
HOST=$($W --json projects get shop | jq -r .url | sed 's|.*//||;s|/$||')
ask() { curl -s "$@" -H "Host: $HOST" -H 'Cookie: hunter2=1' 'localhost:8080/hunter2?hunter2' -o /dev/null -w '%{http_code} %{time_total}\n'; }
kill -9 "$(curl -s -H "Host: $HOST" localhost:8080/whoami)"; ask        # 502, until the agent starts it again
sleep 10; grep weft-router /tmp/posthog.jsonl | jq -c '[.log.body.stringValue, .log.attributes]'
grep weft-router /tmp/posthog.jsonl | grep -c -e hunter2 -e "$HOST"      # 0
$W servers weft-logs srv_a off; sleep 35; ls $D/lines.sock                # no such file
```

The line "an app did not answer" has `project`, `revision` and `server`, and `router-a.log` has the host beside them.

The walk tries the first half and this (`limits`: "an agent asked for its own lines …", "a router beside an agent asked for
its lines …").

Last run 27 December 2026: see below.

## Last run

- Date: 2026-12-27
- Flow: An agent's own lines in its control plane's operator's PostHog (decision 0939): the e2e stack on Postgres, apps as plain processes, from level `info`. While the server was off, a build of a branch that does not exist failed and nothing of `weft-agent` reached the stand-in. Switched on, the same deploy gave "taken" and "failed" and the next one "taken" and "succeeded", each with its job's `id`, `kind`, `project` and `revision`; neither the branch nor the repository was in any of them, and `agent-a.log` had why. Then behind a proxy that held every batch unanswered: four deploys took 565 to 686 ms with the server on and 919 to 1,068 ms with it off, just before; a request's line was in `weft logs` within 1.1 s in both; edge, frozen after its idle minute, answered its first request in 0.12 s in both. `agent-a.log` said once "this agent's own lines were dropped, not sent to the control plane lines=8 why=8: cannot reach the control plane at http://127.0.0.1:4799: timeout: global"
- Result: Pass
- Date: 2026-12-27
- Flow: The router's own lines through the agent (decision 1336): the same stack, from level `info`. Switched on, `lines.sock` was there, `srw-------`. shop's process was killed and its next visitor got a 502 in 1.7 ms; the stand-in had one line of `weft-router`, "an app did not answer", with shop's `project`, its `revision`, `server` srv_a and `error` "client error (Connect): tcp connect error: Connection refused (os error 111)". The path, query, cookie and host of that request were in none of it, and `router-a.log` had the host. Switched off, the socket was gone within 16 s
- Result: Pass
