# 57. Stopping a drain

A control plane on :4790 with data in memory and the dashboard, signing people in at the GitHub stand-in on :4701,
and two real agents, each with a real router on its own address: `srv_a` (1024 MB, 127.0.0.11) and `srv_b` (2048 MB,
127.0.0.12), with systemd's umask, their data in `/tmp`, and the repositories of `tools/e2e/repos.sh` as their
`WEFT_GIT_BASE` (`file://`).

```sh
weft members add octocat
weft projects create shop --repo acme/shop; weft projects create site --repo acme/site
weft deploy shop; weft deploy site     # srv_a alone is up: both are placed on it
# then srv_b's agent and router start
weft servers drain srv_a; weft servers undrain srv_a; weft servers undrain srv_a; weft servers undrain srv_9
weft servers drain srv_a               # then "Stop draining" on srv_a's row in the dashboard, as octocat
weft mcp                               # tools/list, then undrain_server on srv_b
```

The drain said "Moving shop from srv_a to srv_b: srv_a is draining, and its other app moves after it." The undrain,
straight after, said "srv_a takes apps again. shop still moves to srv_b, as it had begun to; nothing more moves off
srv_a."; the second "srv_a was not draining: it takes apps."; srv_9 got exit code 5 and "no server srv_9 in this
team". shop's move reached "started" (srv_a forwarding to srv_b), and both routers answered "shop v1". Over the next
three half-minute turns of the loop `weft servers list` showed srv_a online, still running site, and no move booked
for it. `weft activity` said "the operator's token: stopped draining srv_a" with "it takes apps again, and the apps
already moved stay moved; shop's production still moves to srv_b, as it had begun to".

The second drain booked site. In the dashboard srv_a's row said "draining", named both moves, and offered "Stop
draining" beside Remove, at desktop and phone widths. Pressing it showed "srv_a takes apps again. site still moves to
srv_b, as it had begun to; nothing more moves off srv_a." above the list, and the row turned "online". site's move went
on: within 20 s srv_b ran shop and site, srv_a held none, and both routers answered "site v1" (srv_a's by forwarding).
`weft activity` named octocat as the one who stopped the drain. `weft mcp` listed `drain_server` and
`undrain_server`, and `undrain_server` on srv_b answered `was_draining: false`. Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: Stopping a drain: `weft servers undrain` during a move (the move goes on, nothing more is booked), again (not draining), on an unknown server (exit 5); the dashboard's "Stop draining" as octocat at desktop and phone widths; `undrain_server` over `weft mcp`
- Result: Pass (decision 0071)
