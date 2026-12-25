# 194. Refusals and secret reads in the activity log

The activity log kept changes only, so a team could not see an agent token trying what it may not, nor who read its
variables' values. A request the API refuses is now written down as refused, with why, once a minute for each caller
and operation, and so is every read of variables' values or of a server's install script (decision 0190):

```sh
weft tokens create --name claude --project shop          # an agent token for shop's previews
WEFT_TOKEN=<the agent's> weft env set shop API_URL https://api.example.com   # exit 4, three times
weft env pull shop --environment production              # as the operator
weft activity    # "... env.pull /v1/projects/shop/env/values/production", and "agent token claude (...) of the
                 # operator: env.set /v1/projects/shop/env/API_URL (refused)" once, with why on the next line
```

Last run 13 December 2026: see below.

## Last run

- Date: 2026-12-13
- Flow: The API's refusals and secret reads in the activity log (decision 0190): this build's control plane, in memory on 127.0.0.1:4790, and weft command. `weft projects create shop`, then an agent token for shop's previews (`weft tokens create --name claude --project shop`). With it, `weft env set shop API_URL ...` three times, each exit 4 with "this token reaches the previews of shop only: this changes or reads production. Make a token with `--reach production` for that", then `weft rollback shop`, exit 4, and `weft env list shop`, exit 0; then `weft mcp` with the same token, whose `set_env` answered `isError` with the same words. The operator set the variable and ran `weft env pull shop --environment production` and `weft env list shop`. `weft activity`: "the operator's token: env.pull /v1/projects/shop/env/values/production", the operator's env.set, "agent token claude (tok_…) of the operator: projects.rollback /v1/projects/shop/rollback (refused)" and "... env.set /v1/projects/shop/env/API_URL (refused)", each with the refusal's words on the line below, once each though env.set was refused four times (three from the command, one through MCP), and no `env.list`; no value of the variable anywhere in it. 61 s later the agent token's env.set was refused again and written again: two such lines. `weft activity --json` gave the refusals `done: false` and the pull `done: true`
- Result: Pass
