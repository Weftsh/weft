# 173. A server quiet as long as a failover waits says nothing of its apps

What a server said of its apps counts only until its agent has been quiet as long as a failover waits (decision 0177):
past that its apps may already run on another server, so it reads as running nothing while it is still online, and the
deployments read the app where it starts again. Set up as for 172 without srv_three, shop placed on srv_two:

```sh
$W servers list   # srv_two ... shop; 1 running
# stop srv_two's whole machine as in 167, then between half a minute and a minute later:
$W servers list            # srv_two online, 0/4096 MB, nothing running; srv_one shop; 1 running
$W deployments list shop   # running
```

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: A server quiet as long as a failover waits says nothing of its apps (decision 0177): this build's control plane on Postgres and two servers on one machine, each a real agent and router at port 80: srv_one at 127.0.0.1 (2048 MB), srv_two at 127.0.0.2 (4096 MB). shop, a Procfile app from acme/shop, was placed on srv_two, which had the most room, and answered "hello from shop" there 2 s after the deploy; `weft servers list` read srv_two "shop; 1 running". srv_two's agent, router, pasta and container were killed at once. 32 s later the activity said "started shop's production again on srv_one: srv_two stopped answering" ("its agent has not called for 37 s and its router was not reached: 127.0.0.2 is a private or local address"). At 35 s and at 48 s of quiet, srv_two read "online", 0/4096 MB, with no "1 running", where in 172 it still read "1 running" until it was offline; srv_one read "shop; 1 running", and the deployments list read shop running; shop answered "hello from shop" at 127.0.0.1. At a minute srv_two read offline, and the activity said "srv_two went offline and its router was not reached: any apps it ran were started again on the team's other servers". The activity also said "shop's production is down": the run's uptime probe asks 127.0.0.3 (`WEFT_UPTIME_VIA`), where no server ran this time
- Result: Pass, after a fix
