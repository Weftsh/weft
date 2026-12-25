# 197. Production while its server builds the preview that was promoted

`weft promote` of a preview builds its commit again as production's, on production's server (decision 0248). Production
goes on serving the deployment before until the new one answers, and where its build fails, by the project's rules as they
are now (decision 0036). The script starts a stack of its own on ports and in a folder that are its own, asks
production ten times a second (`tools/e2e/ask.py`) through a promote, a rollback, a build that fails and a project made
private meanwhile, prints what each command said and how every request was answered, and stops what it started:

```sh
BIN=target/debug W=/tmp/w-prom PORT=4830 tools/e2e/promoted.sh
AGENTS=<another build's folder> tools/e2e/promoted.sh             # its agents and routers beside this control plane
```

Every request but those to the private project should be answered 200, by the version before and then by the new one.

Last run 23 December 2026: see flow 198.

## Last run

- Date: 2026-12-22
- Flow: What production is served by while its server builds the preview it was pointed at (decision 0222): `tools/e2e/promoted.sh`, this build's control plane in memory, srv_a labelled `prod` and srv_b `preview`, each with a router, apps as plain processes, shop's build held to 10 s, and a visitor asking production ten times a second. v2, built on srv_b, promoted: "srv_a serves it once it has its build" and not "now serves", and every request answered, by v1 and then by v2; `weft rollback shop`: "now serves", v1 at once, 41 of 41; v3, which srv_a could not build, promoted: "srv_a could not build it and tries again; until it can, it goes on serving rev_…" with why ("`npm run build` exited with 1: the registry refused shop's packages") in `weft deployments list`, once in the activity log and in the dashboard's Deployments tab at 1280 and 375 px, v1 served throughout, and v3 once srv_a could build it: 859 of 859; v4 promoted and shop made private 2 s later: 404 to the next request, and v4 to nobody
- Result: Pass
