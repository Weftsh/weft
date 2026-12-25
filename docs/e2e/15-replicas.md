# 15. Replicas

The shop's `/slow` answers after two seconds and `/whoami` answers with the replica's process id.

```sh
for i in $(seq 1 30); do r shop.weft.localhost /slow/$i -o /dev/null -w "%{http_code}\n" & done; wait
pgrep -fc '^node server.js'                # 4: 30 in flight wants four replicas of eight each
for i in $(seq 1 12); do r shop.weft.localhost /whoami; done | sort | uniq -c   # three to each replica
```

Then change the shop's answer, push it, and `$W deploy shop` while a loop sends a request every 20 ms: the new
revision starts with four replicas too, the old four leave the upstreams once the router has let go of them,
and they stop once drained. With no traffic, one replica goes each minute until one is left. On the last run:
four replicas about 1.5 seconds into the spike, all 30 answered; 1,299 requests through the deploy, all 200
(134 from v1, then 1,165 from v2); four, three, two, one over the next three minutes.

The first run found one bug, fixed with a test: sequential requests all went to the first replica, since a tie
always went to the first, so ties now take turns. A second came from reviewing the design while running it, and
is also fixed with a test: a request that had read the old routing table could find its revision just
unpublished, so the agent now waits until the router has let go of it (`must-fail-unrouted`,
`must-fail-tableonly`).

## Last run

- Date: 2026-12-02
- Flow: Replicas: a spike adds them on the same server, light traffic spreads over them, a deploy under load drops nothing, calm removes them one a minute
- Result: Pass, after a fix (decision 0035)
