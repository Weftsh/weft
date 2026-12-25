# 56. Moving apps between real servers, with requests flowing

Flows 54 and 55 played the servers through the agent API. Here both are real: a control plane on :4790 with data in
memory, pointed at the Hetzner stand-in on :4792, and two real agents, each with a real router on its own address and
the same port, as two machines would have: `srv_own` (4096 MB, `WEFT_PUBLIC_ADDRESS=127.0.0.1`, its router on
127.0.0.1:8091) and the server Weft made in the stand-in (8192 MB, 127.0.0.2, its router on 127.0.0.2:8091). Both
agents run as root, with systemd's umask (022), their data in `/tmp`, and the repositories of `tools/e2e/repos.sh` as
their `WEFT_GIT_BASE` (`file://`).

```sh
weft clouds connect hetzner --region fsn1 --max-servers 2; weft clouds scaling hetzner dry-run
weft servers create hetzner             # then its agent and router start, with the id it was given
weft projects create shop --repo acme/shop; weft projects create site --repo acme/site
weft projects create diag --repo acme/diag   # a static build that writes down what its build container saw
weft deploy shop; weft deploy site; weft deploy diag   # all three placed on the made server: the most room
weft domains add shop shop.example      # an apex: "A @ 127.0.0.2"
# a client asks the made server's router for shop.weft.localhost, shop.example and site.weft.localhost, every 50 ms
weft servers drain srv_…                # the made server
weft servers destroy srv_…              # once every move is over
```

The drain answered "Moving diag from srv_… to srv_own: srv_… is draining, and its other 2 apps move after it, one at
a time." diag's move reached "switched" and stopped there: a static site has no process, and the agent never said it
ran. With that fixed (`471fc36`) and srv_own's agent restarted, diag's move reached "started" at once, then site moved
(booked to started in 12 s), then shop (12 s). In each, srv_own's routing table named the app arriving, then arrived; the made
server's named it leaving, then forwarding to 127.0.0.1, shop.example included. `weft servers list` named every move
under both servers, and `weft domains list shop` said `A @ 127.0.0.1` from the moment shop's move was booked.
Afterwards the made server ran no container, and srv_own ran shop's.

Each move was over ten minutes after its switch, at the next half-minute step (diag at 07:00:00, site at 07:04:00, shop
at 07:04:30): "drain: moved shop's production from srv_… to srv_own" ("it runs there, and the names point there"). The
made server's table then kept `shop.example` alone, forwarding to 127.0.0.1, and `weft servers list` said under it
"forwards shop.example until its A record points at 127.0.0.1". The client sent 47,028 requests from 06:49:30 to
07:04:42. shop.example got 200 every time (16,012). shop.weft.localhost got 15,784 200s, then 404 from 07:04:30, and
site.weft.localhost got 15,232 200s, then 404 from 07:04:00: each name's first 404 came at the moment its move was
over. By then that name points at srv_own, and the made server's router no longer takes it. Through srv_own's router
both names answered 200, and shop.example through the made server's router still reached shop on srv_own.
`weft servers destroy` said "Destroyed srv_… in hetzner." and "shop.example still pointed at srv_…: point its A
record at 127.0.0.1". srv_own's table no longer named a forwarder, and the stand-in held no servers.

Then, with `644148f`: a fresh control plane, srv_own and srv_two (127.0.0.2) as real agents and routers, shop and site
on srv_two, shop.example on shop, and srv_two drained. The drain moved shop first and said
"point shop.example's A record at srv_own's address, 127.0.0.1". site.example was added to site before the drain
booked it. When it did, `weft activity` said "drain: moving site's production from srv_two to srv_own" and "srv_two is
draining; point site.example's A record at srv_own's address, 127.0.0.1". Before, only the drain's answer named a
record, so only for the first app.

Uptime checks said each production was down throughout: `weft.localhost` names do not resolve here, since no names
are published. Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: Moving apps between real servers, with requests flowing: a control plane with the Hetzner stand-in, srv_own and a made server as real agents and routers; shop, site and diag drained off the made server one at a time while a client asked for three names every 50 ms; shop.example answering 200 throughout through the forward; the made server destroyed once every move was over; then a later app's record named in the activity log
- Result: Pass (decision 0071), after two fixes: a static site's move never said it ran, and only the drain's answer named a record
