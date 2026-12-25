# 98. A change to a variable deploys again what runs

With `shop` created and `GREETING` set before anything was deployed ("It applies from the next deploy."), production
and the preview of `feature/login` deployed, and a bypass token in a file only root reads:

```sh
$W env set shop GREETING "hello again"                    # both environments, each deployed again
r shop.weft.localhost /cart                               # "greeting=hello again", 6.9 s after the set
$W env set shop GREETING bonjour --environment preview    # the preview alone
$W env set shop GREETING hola --environment production --no-redeploy   # no deployment: production still "hello again"
$W env set shop API_URL https://api.example.com --dry-run # lists both deploys, makes none, sets nothing
$W env set shop LEVEL 3 --environment production --json   # redeploys: production, main at its commit, the new id
$W env unset shop GREETING                                # both deployed again: "greeting=undefined"
$W deploy rdfolder --folder ./folder && $W env set rdfolder X y   # kept, with why
```

Each answer named the deploys it made, `production: main at 2c7cd5c282e0, https://shop.weft.localhost` and `preview:
feature/login at 1d74b0e390c4, …`, and the deployment count went 2, 4, 5, 5, 5, 6, 8 through the steps above; the
preview answered through its bypass token with each value it was given. The folder's project said "Production was
deployed without a commit (from a folder, say), so it cannot be built again from here: deploy it again to take the new
values" and made no deployment; the first run printed it starting in lower case on a line of its own, which is fixed.
In Chrome, signed in as octocat through the GitHub stand-in, the Variables tab set `THEME` for both environments and
said "Set THEME for production and previews. Deploying production and the preview of feature/login again so they take
it." in 87 ms at 1280 px and 95 ms at 390 px, with nothing scrolling sideways and no failed request; the row's
"Production does not have it yet" was true until production's new deploy, made after the variable, was live. `weft
mcp`'s `set_env` and `unset_env` take `no_redeploy`; a `set_env` dry run listed both deploys, and `unset_env` with
`no_redeploy` removed the variable and made no deployment. Last run 7 December 2026.

## Last run

- Date: 2026-12-07
- Flow: A change to a variable deploys again what runs (decision 0109): `env set` on shop with production and the preview of feature/login live deployed both again at their commits, each serving the new value 6.9 s later; a preview-only change rebuilt the preview alone; `--no-redeploy` and a dry run made no deployment, the dry run listing both; `env unset` rebuilt both, which then read the variable as unset; a folder's deploy kept, with why; `--json` naming the new deployment; the dashboard's Variables tab saying what it deployed again at 1280 and 390 px, nothing scrolling sideways, and the badge gone once production's new deploy was live; MCP's `set_env` dry run and `unset_env` with `no_redeploy`
- Result: Pass, after a fix
