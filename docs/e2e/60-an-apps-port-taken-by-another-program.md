# 60. An app's port taken by another program

A control plane on :4790 (data in memory), an agent srv_p running apps in containers (as root, runc installed) with
its data in `/tmp/wp`, its router on :8090, and two repositories served from files: acme/shop, and acme/slow, a Node
server that listens on its `PORT` only eight seconds after it starts. Beside them, a stranger: a script that watches
the agent's cgroups for a new web container, reads `PORT` from its processes' environment, listens on that port
first, and writes down each connection it takes.

```sh
weft projects create shop --repo acme/shop; weft deploy shop   # then the router with Host: shop.weft.localhost
weft projects create slow --repo acme/slow; weft deploy slow   # the stranger takes its port before it listens
curl -H 'Host: slow.weft.localhost' http://127.0.0.1:8090/  # weft-bare-host: own control plane (#1554); five times
```

Shop was built and served in its container ("shop v1 greeting=undefined path=/"), its node process among the pids in
its cgroup's `cgroup.procs` and holding the socket on its port, so the agent took it for the app's own. For slow, the
stranger took port 21640 and was connected to once; the agent said `another program listens on an app's port: starting it
on another project="prj_…" revision="rev_…" process="web" port=21640`, and all five requests through the router were
answered "slow on port 11562", by the app, none by the stranger. Before this change the agent took any answer on the
port for the app's, and the router would have sent slow's requests to the stranger. Last run 5 December 2026.

A stranger that takes the port and does not listen there is one too (#1093). On the test stack (`tools/factory/stack.sh
up`, plain processes), with an app that waits four seconds before it listens and a script that binds its first `PORT`
meanwhile, the agent said the same warning, and the deploy went live on another port and answered through the router.
Before, such a deploy failed with `the web process exited with code 1 before listening on its PORT` (as the test
`an_app_that_ended_as_its_port_was_taken_goes_on_another` shows without the change; not tried by hand).

## Last run

- Date: 2026-12-25
- Flow: An app's port taken by another program, this time only the stranger that does not listen, on plain processes: deployed on another port and answered through the router. On 5 December: shop served from its container, its socket held by a pid in its cgroup; slow's `PORT` taken by a stranger before slow listened, the agent seeing the socket was not slow's and starting it on another port, every request through the router answered by slow and none by the stranger
- Result: Pass
