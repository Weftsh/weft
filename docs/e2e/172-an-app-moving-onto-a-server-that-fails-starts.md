# 172. An app moving onto a server that fails starts on another

A move that has switched has placed its app on its target, so a target that then fails is a failed server like any
other: its app starts on another of the team's servers, and its move ends in the same compare-and-set, said before
the app (decision 0177). Set up as for 167 with a third server, srv_three at 127.0.0.3 with 2048 MB, started once shop
runs on srv_one, and srv_two given the most room so the drain takes shop there:

```sh
source tools/e2e/env.sh
$W servers drain srv_one   # Moving shop from srv_one to srv_two.
$W servers list            # srv_one forwards its requests until its names point at srv_two
# stop srv_two's whole machine as in 167, then about half a minute later:
$W activity   # stopped moving shop's production from srv_one to srv_two (srv_two failed: …)
              # started shop's production again on srv_three: srv_two stopped answering
dig +short @127.0.0.1 -p 5355 $(host shop.weft.localhost)   # 127.0.0.3
```

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: An app moving onto a server that failed starts on another, and its move stops (decision 0177): this build's control plane on Postgres, its name server on 127.0.0.1:5355 publishing private addresses, and three servers on one machine, each a real agent and router at port 80: srv_one at 127.0.0.1 (2048 MB), srv_two at 127.0.0.2 (4096 MB), srv_three at 127.0.0.3 (2048 MB). shop, a Procfile app from acme/shop, deployed while srv_one was the only server, answered "hello from shop" there. `weft servers drain srv_one` moved it to srv_two, which had the most room: 10 s later srv_two answered "hello from shop" and the list read "srv_one forwards its requests until its names point at srv_two" (the move started, in its forwarding window). Then srv_two's agent, router, pasta and container were killed at once. Asked every 2 s: srv_one, still forwarding to srv_two, answered nothing in 2 s and the name read 127.0.0.2; 31 s later the activity said "stopped moving shop's production from srv_one to srv_two" ("srv_two failed: its agent has not called for 37 s and its router was not reached: 127.0.0.2 is a private or local address") and just after it "started shop's production again on srv_three: srv_two stopped answering", each once; the name read 127.0.0.3, srv_three (srv_one draining, so never chosen) answered "hello from shop" 2 s later, and srv_one answered 404 for shop, forwarding nothing more. Between 30 s and a minute of quiet srv_two still read "online" with "1 running" and 0/4096 MB placed; at a minute it read offline with nothing of shop, and 12 s later the activity said "srv_two went offline and its router was not reached: any apps it ran were started again on the team's other servers"
- Result: Pass
