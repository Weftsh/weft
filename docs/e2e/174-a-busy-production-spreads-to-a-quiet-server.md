# 174. A busy production spreads to a quiet server, and leaves once calm

A production that keeps its server busy runs on a quiet server of the team as well, its names pointing at both, and
leaves it once calm (decision 0178). The stack with one processor per agent, so a busy app crosses the threshold, and
a second server on the next loopback address:

```sh
WEFT_E2E_HTTPS=1 WEFT_CPUS=1 tools/e2e/up.sh       # srv_a at 127.0.0.1
# srv_b: a second agent (WEFT_SERVER_ID=srv_b, WEFT_PUBLIC_ADDRESS=127.0.0.2, WEFT_RUNTIME=processes, its own
# WEFT_DATA_DIR) and its router on 127.0.0.2:8080 and :8443
$W projects create busy --repo acme/busy && $W deploy busy      # placed on srv_a
curl -H 'Host: busy.weft.localhost' http://127.0.0.1:8080/burn   # a worker thread spins until /calm
$W activity          # within about four minutes: spreading busy's production from srv_a to srv_b
$W servers list      # srv_b: busy (spread from srv_a); 1 running
$W deployments list busy                                         # running on srv_a and srv_b
# an A query for busy.weft.localhost to the control plane's name server, 127.0.0.1:5353: 127.0.0.1 and 127.0.0.2
curl -H 'Host: busy.weft.localhost' http://127.0.0.1:8080/calm   # and on 127.0.0.2:8080
$W activity          # about four minutes on: busy's production leaves srv_b
$W servers list      # srv_b: busy (spread from srv_a, leaving), and ten minutes on nothing
```

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: A busy production spreads to a quiet server and leaves it once calm (decision 0178): the e2e stack on Postgres (`WEFT_E2E_HTTPS=1 WEFT_CPUS=1 tools/e2e/up.sh`), srv_a at 127.0.0.1 (2048 MB, 1 processor, apps in runc), and srv_b, a second real agent and router at 127.0.0.2 (2048 MB, 1 processor, plain processes). busy, a Node app from acme/busy whose `/burn` keeps a worker thread spinning and `/calm` stops it, was placed on srv_a beside shop. Its burn began at 09:20:19; at 09:24:02 the activity said "autoscaler: spreading busy's production from srv_a to srv_b", srv_a's apps "would use 82% of its 1 processor in 10 minutes, up from 81%, above 80%; srv_b is quiet and has room for it". The team has no bucket, so srv_b took a rebuild job of the same revision and built it (Node 26.15.0, npm install); its web process started at 09:24:00. Then `weft servers list` read srv_b "busy (spread from srv_a); 1 running", 512/2048 MB; `weft deployments list busy` "running on srv_a and srv_b"; Weft's DNS gave busy.weft.localhost and its preview name [127.0.0.1, 127.0.0.2], shop only 127.0.0.1; srv_a's router answered from its container, srv_b's from its own process; srv_b's table named both of busy's names with `spread_from: srv_a`. The dashboard at 1280 and 390 px read srv_b "Runs busy (spread from srv_a) 1 running" and busy "Running on srv_a and srv_b.", nothing sideways. Calmed at 09:27:30; at 09:31:58 "autoscaler: busy's production leaves srv_b" ("used no more than 30% of their processors in each of the last 3 minutes, and its requests are not rising"); srv_b read "(spread from srv_a, leaving)", the deployments "running on srv_a; srv_b leaving", DNS 127.0.0.1 alone, and srv_b's router still answered busy. At 09:42:33 srv_b ran nothing (0/2048 MB), its table and router no longer knew busy, DNS still gave 127.0.0.1 alone, and the dashboard showed busy on srv_a alone. busy has no crons or workers, so the run says nothing of them
- Result: Pass
