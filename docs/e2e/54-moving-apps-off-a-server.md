# 54. Moving apps off a server

A control plane on :4790 with data in memory, pointed at the Hetzner stand-in (`tools/e2e/cloud.mjs` on :4792), and two
servers played through the agent API with the agent token (read from a file, never printed): `srv_own`, which the team
connected itself (4096 MB, 127.0.0.1), and one Weft made in the stand-in (8192 MB, 127.0.0.2). Each called in every
15 s, carrying what it had reached in each move.

```sh
weft clouds connect hetzner --region fsn1 --max-servers 2; weft servers create hetzner   # the made server calls in
weft projects create shop --repo acme/shop; weft projects create blog --repo acme/blog
weft deploy shop; weft deploy blog              # both claimed and built by the made server, which has more room
weft domains add blog blog.example              # an apex: "A @ 127.0.0.2", so it reaches blog by that address
# past the autoscaler's five-minute cooldown, then:
weft domains remove blog blog.example
# each move: the target says staged, the leaving server stopped, the target running
```

With blog's apex domain on, the autoscaler left the made server alone six minutes after making it, though the pool
was at 8%. Nineteen seconds after the domain went, `weft activity` said "autoscaler: draining srv_… to remove it: its
apps move to the team's other servers, one at a time" ("apps set aside 1024 of 12288 MB on active servers (8%), below
30%") and "autoscaler: moving blog's production from srv_… to srv_own", and `weft servers list` showed it draining.
srv_own's routing table named blog arriving; once it said staged, the made server's named it leaving; once that said
stopped, srv_own's named it arrived, with 127.0.0.2 as a forwarder, and the made server's forwarding to 127.0.0.1.
The moment srv_own said running, the autoscaler booked shop's move, and shop went the same way: both ran on srv_own,
the made server forwarding all four of their names. Ten minutes after each switch (no names are published here, so
the window runs from the switch), the log said "autoscaler: moved blog's production from srv_… to srv_own (it runs
there, and the names point there)", then the same of shop, and 30 seconds later "autoscaler: destroyed srv_… in
hetzner (srv_… is draining and runs no apps)": the list showed it removed, srv_own running blog and shop, and the
stand-in held no servers. Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: Moving apps off a server: the autoscaler, through the Hetzner stand-in, leaving a server it made alone while a production on it had an apex domain; the domain removed, draining it, moving blog and then shop to the team's own server one at a time as each agent said what it had reached, the server it left forwarding both through their windows, and then destroying it in the cloud
- Result: Pass (decision 0071)
