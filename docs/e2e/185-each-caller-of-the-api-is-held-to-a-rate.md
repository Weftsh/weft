# 185. Each caller of the API is held to a rate

The control plane holds each person or agent token, each team's people and agent tokens together, each app's own key
and each server's agent to a rate of its own, and answers a call over it `429 rate_limited` with `Retry-After`; the CLI
exits 9, and an agent waits and sends the call again, for up to a minute in all (decision 0184). The operator is never
held back. A control plane with low limits, and a recorder between it and the agent:

```sh
WEFT_API_LIMIT=ten/60 weft-control-plane                    # exit 1: "... is not requests in seconds ..."
WEFT_API_LIMIT=5/60 WEFT_TEAM_API_LIMIT=8/60 WEFT_SERVER_API_LIMIT=30/60 weft-control-plane &   # on :4790
WEFT_TOKEN=$(cat claude) weft deployments list shop         # five times: answered
WEFT_TOKEN=$(cat claude) weft deploy shop --branch fix/login   # exit 9: "... try again in 12 seconds"
WEFT_TOKEN=$(cat codex) weft deployments list shop          # three times, then exit 9: "... together"
WEFT_TOKEN=$(cat token) weft deployments list shop          # the operator: 20 of 20
weft servers connect 127.0.0.1 --user root; weft servers install-script <id>   # its agent sent through :4791
for i in $(seq 30); do weft jobs enqueue shop --path /api/email --attempts 1; done   # 189 held back, all answered
```

Last run 11 December 2026: see below.

## Last run

- Date: 11 December 2026
- Flow: Each caller of the API is held to a rate (decision 0184): this build's control plane in memory on 127.0.0.1:4790 with `WEFT_API_LIMIT=5/60`, `WEFT_TEAM_API_LIMIT=8/60` and `WEFT_SERVER_API_LIMIT=30/60`, a recorder on :4791 between it and the agent writing each answer's status and `Retry-After`. Started with `WEFT_API_LIMIT=ten/60` first, it stopped at once: "WEFT_API_LIMIT `ten/60` is not requests in seconds, such as 1200/60, or `off`", exit 1. Its first lines said "the API takes 5 a minute from each person and agent token, 8 a minute from each team's people and agent tokens together, 6000 a minute from each app's own key and 30 a minute from each server's agent (decision 0184)". Two agent tokens of the operator's team, `claude` and `codex`: claude's `weft deployments list shop` was answered five times; its sixth call, `weft deploy shop --branch fix/login`, exited 9 with "too many requests from agent token claude (tok_…) of the operator: the API takes 5 a minute from each person and agent token (decision 0184): try again in 12 seconds", curl's answer was `429` with `retry-after: 12` and `"code":"rate_limited"`, and shop had no deployment. codex was answered three times, the team's eighth, and its fourth exited 9 with "too many requests from team_default's people and agent tokens together: the API takes 8 a minute from each team (decision 0184): try again in 4 seconds". The operator's token was answered 20 times of 20. Once its wait was over, claude's deploy was made (`rev_yawnbwsgt1s36epn`, building; it failed later as the branch is not in the copy of the repository). A server connected as 127.0.0.1 (`weft servers connect`), its agent started by hand with its install script's key and sent through the recorder, its router on :18580: production built, and `/` with `Host: shop.weft.localhost` answered 200, "site v1". 30 background jobs queued, one attempt each: in 53 s the agent made 246 calls, 57 answered and 189 held back with `Retry-After` 1 or 2; 18 different calls were held back (15 of them delivery reports), each was answered on a later try, no delivery report was answered twice, all 30 jobs were `done` on their first attempt with 200, and the agent's log said nothing failed. Soon after, a whole half minute of its calls was answered with none held back.
