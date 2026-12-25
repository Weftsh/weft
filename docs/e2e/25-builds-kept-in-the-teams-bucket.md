# 25. Builds kept in the team's bucket

On a fresh stack started with the bucket switch (`tools/e2e/down.sh --wipe`, `repos.sh`,
`WEFT_STORAGE_PRIVATE_ENDPOINTS=1 up.sh`) and a bucket `e2e-weft` made in moto (flow 24): `AWS_SECRET_ACCESS_KEY=x
$W storage connect --endpoint http://127.0.0.1:5056 --region us-east-1 --bucket e2e-weft --access-key-id x`, then
`$W projects create shop --repo acme/shop`, `echo hello | $W env set shop GREETING`, `$W deploy shop`. It goes ready
and `r shop.weft.localhost /` answers `shop v1 greeting=hello path=/`; within a second the bucket holds
`weft/images/<project>/<revision>.tar.gz`, and `$W logs shop` has a `build` line: "kept this build in the team's
bucket, for any server that lacks it". The archive (`tar tzvf`) is `weft.json`, with the commit and the deploy spec,
and the checkout under `build/`: no `.git`, and `hello` appears nowhere in it.

Stop srv_a's agent and router, move `$E/git/acme/shop.git` away (a clone now answers "not found"), and start both
again on an empty `$E/data-a`, the agent with `WEFT_AGENT_TOKEN=$(cat $E/agent-token)` and the rest as `up.sh` has
it. Within seconds `r shop.weft.localhost /` answers `shop v1 greeting=hello path=/` again, `$W deployments list
shop` still shows the one deployment in production, and `$W logs shop` adds "took the build from the team's bucket:
nothing was cloned or built". Move the repository back afterwards. The first restart left out the agent's token,
which `up.sh` exports itself: the agent said so and stopped. Last run 3 December 2026.

## Last run

- Date: 2026-12-03
- Flow: Builds kept in the team's bucket: a deploy leaves the build in a moto bucket; the server loses its data folder and the repository is gone, and it serves the app again from the bucket, with its variables, building nothing
- Result: Pass
