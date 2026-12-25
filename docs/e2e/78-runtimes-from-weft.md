# 78. Runtimes from Weft

srv_a's agent started with no Node on its `PATH` (`PATH=/usr/sbin:/usr/bin:/sbin:/bin`; this sandbox's Node is in
`/opt/node22` and `/usr/local/bin`), building and running in runc containers, fetching from nodejs.org and the npm
registry (decision 0090; behind this sandbox's proxy, `SSL_CERT_FILE` names its roots). acme/runtime, from
`repos.sh`, asks for Node `20.x` by `engines.node` and pnpm by `packageManager: pnpm@9.15.0`; its build writes the
versions it ran on, and its server answers with those and its own.

```sh
$W projects create runtime --repo acme/runtime && $W deploy runtime && ready runtime
$W logs runtime | grep -E 'Node|pnpm 9'   # Node 20.20.2, fetched from nodejs.org; pnpm 9.15.0, fetched from registry.npmjs.org
r runtime.weft.localhost /                # built on v20.20.2 with pnpm pnpm/9.15.0 ...; running on v20.20.2, pnpm 9.15.0
$W deploy runtime && ready runtime        # its log: Node 20.20.2, kept on this server; pnpm 9.15.0, kept on this server
$W run runtime "node --version && pnpm --version"   # v20.20.2, 9.15.0
$W deployments list runtime               # under each deployment built since: runs on Node 20.20.2 with pnpm 9.15.0
```

The dashboard's Deployments tab for runtime, production's "Runs a web process" opened, lists "A web process, `pnpm run
start`" and "On Node 20.20.2 with pnpm 9.15.0", at 1280 and 390 px, in light and dark, with nothing sideways.

Then a rebuild on the Node its build ran on. A mirror in a folder published Node 20.99.0 (a stand-in) as the newest
20.x beside 20.20.2, and the agent was started again with `WEFT_NODE_DIST=file://<the mirror>/dist`, after production's
`builds/<project>/<revision>.deploy.json` was moved aside, so it told the control plane it lacked that build. The
control plane handed out its rebuild naming the toolchain the revision's build ran on: the rebuild's log said "Node
20.20.2, kept on this server" (the mirror listed 20.99.0 as the newest 20.x LTS release), its spec recorded 20.20.2 with pnpm
9.15.0, and the app still answered "running on v20.20.2". The runtimes feature's rebuild scenario fails without the
control plane's part (it served the newer LTS release). The agent was then started again on nodejs.org. Last run 6
December 2026.

## Last run

- Date: 2026-12-06
- Flow: Runtimes from Weft: acme/runtime (engines.node 20.x, pnpm@9.15.0) built and run in runc by an agent with no Node on its `PATH`, on Node 20.20.2 and pnpm 9.15.0 fetched from nodejs.org and the npm registry, then kept; `weft run` on the same; `weft deployments list` and the dashboard's What it runs saying "runs on Node 20.20.2 with pnpm 9.15.0"; a rebuild of production's revision on the Node it was built on while the mirror the agent was given published a newer 20.x
- Result: Pass
