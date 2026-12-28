# 168. A failed server's app with nowhere to go waits for a server the autoscaler adds

An app a failed server holds, that no other server of the team takes, waits for a server as a build placed nowhere
does: where the team has a cloud connected, the autoscaler adds one, and the next failover pass starts the app on it
(decision 0177). Set up as for 167, with srv_one at 127.0.0.1 (2048 MB) and srv_two at 127.0.0.2 labelled for
previews, the control plane started with `WEFT_HETZNER_API_URL` naming the cloud stand-in:

```sh
source tools/e2e/env.sh
node tools/e2e/cloud.mjs 4792 &
$W servers label srv_two preview                  # no production; takes preview
$W projects create shop --repo acme/shop && $W deploy shop   # placed on srv_one
HCLOUD_TOKEN=e2e $W clouds connect hetzner --region fsn1 --max-servers 2
kill -KILL $SRV_ONE_AGENT $SRV_ONE_ROUTER $(pgrep -P $SRV_ONE_AGENT pasta)   # and its container, as a machine dies
$W activity     # autoscaler: added srv_… in hetzner … apps waiting for a server need 512 MB
# start an agent and router as the server it added, at 127.0.0.3, as its first boot would:
$W activity     # started shop's production again on srv_…: srv_one stopped answering
H=$(host shop.weft.localhost)
curl -s -H "Host: $H" http://127.0.0.3/
dig +short @127.0.0.1 -p 5355 $H   # 127.0.0.3
```

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: A failed server's app with nowhere to go waits for a server the autoscaler adds (decision 0177): this build's control plane on Postgres, its name server on 127.0.0.1:5355, Hetzner's API answered by `tools/e2e/cloud.mjs`, and two servers on one machine, each a real agent and router at port 80 on an address of its own: srv_one at 127.0.0.1 (2048 MB) and srv_two at 127.0.0.2 (4096 MB), labelled `preview` ("no production; takes preview"). shop, a Procfile app from acme/shop, was placed on srv_one and answered 200 there. Hetzner connected in fsn1 with at most 2 servers ("about €9.02 a month at most: €4.51 each"); in the 44 s after, the autoscaler added nothing. srv_one's agent, router and container stopped at once, as a machine dies: 64 s later the activity log said "autoscaler: added srv_n5ten5cgjdwd1je7 in hetzner, near its limit: 1 of 2 servers", why "apps waiting for a server need 512 MB; apps set aside 0 of 4096 MB on active servers (0%)". That server's agent and router were started at 127.0.0.3 with 4096 MB nine seconds later: within 2 s shop answered 200 there, its name read 127.0.0.3, and the log said "started shop's production again on srv_n5ten5cgjdwd1je7: srv_one stopped answering" ("its agent has not called for 81 s and its router did not answer"), once. A minute later nothing more had been added and shop still answered at 127.0.0.3. The offline entry for srv_one still says its apps "keep serving as they were": to be changed with the words of the offline entry
- Result: Pass, after a fix
