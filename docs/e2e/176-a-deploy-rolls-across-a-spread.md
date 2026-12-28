# 176. A deploy rolls across a spread, and a failed home's spread becomes its home

A production spread across servers takes a new deploy server by server, each spread sending its visitors on until it
runs the new revision itself, and when its home fails, a serving spread becomes its home with nothing to build or
start (decisions 0039, 0177 and 0178). The stack as for 174, with no cloud:

```sh
WEFT_E2E_HTTPS=1 WEFT_CPUS=1 tools/e2e/up.sh       # srv_a at 127.0.0.1
source tools/e2e/env.sh
WEFT_E2E_HTTPS=1 WEFT_CPUS=1 tools/e2e/server.sh start b        # srv_b at 127.0.0.2
$W projects create busy --repo acme/busy && $W deploy busy      # placed on srv_a
curl -H "Host: $(host busy.weft.localhost)" http://127.0.0.1:8080/burn   # until busy spreads to srv_b (174)
# srv_b started again with the repository out of its reach:
WEFT_GIT_BASE=http://127.0.0.1:9 WEFT_E2E_HTTPS=1 WEFT_CPUS=1 tools/e2e/server.sh start b
git push && $W deploy busy           # live on srv_a; srv_b's rebuild fails
curl -H "Host: $(host busy.weft.localhost)" http://127.0.0.2:8080/       # answered by srv_a's process, sent on
$W deployments list busy             # running on srv_a; srv_b sending on (and the dashboard's project page)
WEFT_E2E_HTTPS=1 WEFT_CPUS=1 tools/e2e/server.sh start b        # and again, with the stack's git base
$W deployments list busy             # after the next ten-minute round: running on srv_a and srv_b
# srv_a failed whole: its agent and router killed, its containers killed and removed
$W activity                          # within a minute: kept busy's production serving on srv_b, its home now
curl -H "Host: $(host busy.weft.localhost)" http://127.0.0.2:8080/       # answered throughout, by the same process
$W servers list                      # srv_b: busy; srv_a, once started again, none of its old apps
```

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: A deploy rolls across a spread, and a failed home's spread becomes its home (decisions 0039, 0177 and 0178): the e2e stack on Postgres with this build's control plane, srv_a at 127.0.0.1 (2048 MB, 1 processor, apps in runc) and srv_b at 127.0.0.2 (2048 MB, 1 processor, plain processes), no cloud, edge mode off; busy, shop and hot (Node apps) placed on srv_a. busy's burn began at 12:00:58; at 12:05:03 "autoscaler: spreading busy's production from srv_a to srv_b" (srv_a's apps used 88%, 98% and 99% of its processor), srv_b's router answering from its own build of the revision. srv_b's agent was then started with its git base at `http://127.0.0.1:9`, so the repository was out of its reach, and v2 pushed and deployed (12:05:51): live on srv_a at 12:05:57, srv_b's rebuild failed ("fetching the code failed: fatal: unable to access 'http://127.0.0.1:9/acme/busy.git/'"), and srv_b's router answered "busy v2 /, pid 20 in /weft/build", srv_a's process, sent on; srv_b's own process of the old revision was gone. With its git base back (12:06:28), the next ten-minute round rebuilt v2 on srv_b (12:10:21), which then answered from its own build folder. Meanwhile `weft deployments list busy` said "running on srv_a and srv_b" where srv_b ran none of v2. Fixed (dbd1c8b): with that control plane (12:10:50), srv_b's repository out of reach again, v3 deployed at 12:11:07 and live on srv_a at 12:11:09, srv_b sending it on; from 12:11:13 the list said "running on srv_a; srv_b sending on", and at 12:12:20 the dashboard at 1280 and 390 px "Running on srv_a; srv_b sending on.", srv_b "busy (spread from srv_a)", nothing scrolling sideways. In the 12:20 round srv_b rebuilt v3 (12:20:03) and answered "busy v3 /, pid 15396 in /tmp/wb-s/builds/prj_f0k2cfzvhdf161m5/rev_gxnvc2q7qftcpzh3", the list "running on srv_a and srv_b"; shop and hot had spread to srv_b too. Visitors then asked srv_b for busy, shop and hot twice a second, and at 12:22:17 srv_a failed whole: its agent and router killed, its three containers killed and removed. At 12:22:42 the activity said "kept busy's production serving on srv_b, its home now: srv_a stopped answering" ("its agent has not called for 37 s and its router was not reached: could not connect: Connection refused"), and the same for shop and hot; every name of theirs pointed at 127.0.0.2 alone, srv_b's routing table named them with no `spread_from`, and its processes were the same (busy pid 15396, hot pid 26526): nothing started again. All 906 visitors' requests, 12:22:06 to 12:24:48, were answered 200 by srv_b. srv_a's agent and router were started again at 12:23:22 with the same environment: it ran none of its old apps, and at 12:23:59 "autoscaler: spreading busy's production from srv_b to srv_a" (srv_b's apps would use 93% of its processor in 10 minutes, up from 66%); srv_a answered "busy v3 /, pid 20 in /weft/build", the list "running on srv_b and srv_a". Found: the log never said srv_a went offline or came back, and no alert was raised: it failed over at 37 s quiet and was calling again 77 s after its last call, before any half-minute look found it 60 s quiet, and a failover's entries are not alerts (task 304).
- Result: Pass, after one fix: a deployment named a spread running none of it (dbd1c8b); a failed server back within about a minute raises no alert (task 304)
