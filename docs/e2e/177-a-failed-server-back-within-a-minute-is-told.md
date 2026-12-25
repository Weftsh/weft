# 177. A failed server back within a minute is told offline, then back

A server whose apps a failover started elsewhere is told offline then, as an alert mailed to the team's confirmed
addresses, though its agent calls again before the minute that makes a server offline; it is told back once its agent
calls (decisions 0074, 0100 and 0177). The stack as for 176:

```sh
$W alerts add ops@example.test        # confirmed through the link in the relay's mail
# srv_b, running busy, shop and hot, failed whole: its agent, router and apps killed
$W activity                           # within 40 s: started each app again on srv_a, then srv_b went offline (38 s)
# srv_b started again, within the minute
$W activity                           # within half a minute: srv_b is back online after N s
ls /tmp/weft-e2e/mail                 # both mailed to ops@example.test
$W servers list                       # srv_a: busy, shop, hot; srv_b: none
```

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: A failed server back within a minute is told offline, then back, and both are mailed (decisions 0074, 0100 and 0177): the e2e stack as for 176, with this build's control plane started at 13:07:29 with the environment the last one had; srv_a at 127.0.0.1 (apps in runc) holding nothing, srv_b at 127.0.0.2 (plain processes) running busy, shop and hot. `weft alerts add ops@example.test`, confirmed through the link the stand-in relay received (`weft alerts`: "ops@example.test confirmed"). At 13:09:06 srv_b failed whole: its agent, its router and every process its agent ran killed. At 13:09:39 the activity said "started busy's production again on srv_a: srv_b stopped answering" ("its agent has not called for 38 s and its router was not reached: 127.0.0.2 is a private or local address"), the same for shop and hot, and then "srv_b went offline and its router was not reached: any apps it ran were started again on the team's other servers" ("its agent has not called for 38 s; 127.0.0.2 is a private or local address"), mailed to ops@example.test ("Weft: srv_b went offline and its router was not reached"). srv_b was started again at 13:09:42, within the minute: at 13:09:59 "srv_b is back online after 58 s" ("its agent is calling again"), mailed too. Before this build neither was written: no look found srv_b a minute quiet (flow 176). `weft servers list` then: srv_a "busy, shop, hot; 3 running", srv_b none; srv_a's router answered all three from its containers ("busy v3 /, pid 20 in /weft/build"), and srv_b ran none of their processes. A first try of the script, which matched older "went offline" entries in the log, started srv_b again after 3 s: nothing was judged and nothing written, its apps started again on it.
- Result: Pass
