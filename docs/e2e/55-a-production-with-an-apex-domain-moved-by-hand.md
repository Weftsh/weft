# 55. A production with an apex domain moved by hand

The control plane and the Hetzner stand-in as in flow 54, and the same two servers played through the agent API:
`srv_own` (4096 MB, 127.0.0.1) and one Weft made (8192 MB, 127.0.0.2). The autoscaler's scaling was `dry-run`
while blog was set up, so the made server stayed long enough to take its build.

```sh
weft clouds scaling hetzner dry-run; weft servers create hetzner      # the made server calls in
weft projects create blog --repo acme/blog; weft deploy blog          # claimed and built by the made server
weft domains add blog blog.example     # an apex: "A @ 127.0.0.2"
weft servers drain srv_…               # the made server
weft clouds scaling hetzner on
# the move: srv_own says staged, the made server stopped, srv_own running
weft servers destroy srv_…             # once the move was over and its window closed
```

The drain answered "Moving blog from srv_… to srv_own." and "point blog.example's A record at srv_own's address,
127.0.0.1", and `weft domains list blog` said `A @ 127.0.0.1` from then on, though blog still ran on the made server.
Once srv_own said running, its routing table had 127.0.0.2 as a forwarder, and the made server's forwarded
`blog.weft.localhost`, its preview name and `blog.example` to 127.0.0.1. When the window closed, ten minutes after the
switch, the activity log said "drain: moved blog's production from srv_… to srv_own". The made server's table then
kept `blog.example` alone (`{"part":"forwarding","to":"127.0.0.1"}`), and srv_own's kept 127.0.0.2 as a forwarder.
75 seconds later, with scaling on and the pool at 8%, the made server was still listed as draining, with no apps,
and the autoscaler had not destroyed it. `weft servers destroy` said "Destroyed srv_… in hetzner." then
"blog.example still pointed at srv_…: point its A record at 127.0.0.1". srv_own's table no longer named a forwarder,
and the stand-in held no servers. Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: A production with an apex domain moved by hand: blog, built on a server Weft made in the Hetzner stand-in with `blog.example` on its address, moved to the team's own server by `weft servers drain`, which said the A record to change; `weft domains list` naming the new address from the booking on; the server it left forwarding `blog.example` alone once the window closed, kept by the autoscaler though the pool was at 8%, and `weft servers destroy` saying the record still pointed there
- Result: Pass (decision 0071)
