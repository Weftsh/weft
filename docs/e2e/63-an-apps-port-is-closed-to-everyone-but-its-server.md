# 63. An app's port is closed to everyone but its server

This tree's agent and router built as a static release with `WEFT_VERSION=0.3.0`, packed as the Release workflow packs
them with their `SHA256SUMS` in `/srv/releases/v0.3.0`, and a control plane in memory on :4790 that hands servers that
release (`WEFT_RELEASES_URL=file:///srv/releases`). `tools/e2e/systemctl` stands in for systemd, as in flow 41; it
now runs a `Type=oneshot` unit to its end and starts a unit's `Requires` first. The app is a Node server that calls
`listen(PORT)` with no address, as most do, from a bare repository the agent reads (`WEFT_GIT_BASE=file://...`).

```sh
weft --json servers connect 127.0.0.1                               # srv_2han31bha3dh88rv
weft servers install-script srv_2han31bha3dh88rv | PATH=$STAND_IN:$PATH bash
nft list table inet weft
weft projects create web --repo acme/web && weft deploy web
curl -H 'Host: web.weft.localhost' http://192.0.2.2/hi  # weft-bare-host: own control plane (#1554); the router, at the server's own address
curl -m 3 http://192.0.2.2:26741/hi                                  # the app, around the router
curl http://127.0.0.1:26741/hi                                       # the app, as the router asks it
nft delete table inet weft; curl -m 3 http://192.0.2.2:26741/hi      # the rules taken off by hand
systemctl restart weft-firewall; curl -m 3 http://192.0.2.2:26741/hi
weft servers install-script srv_2han31bha3dh88rv | PATH=$STAND_IN:$PATH bash
PATH=$STAND_IN:$PATH weft-uninstall
```

The install took 7 s. It wrote `/etc/weft/firewall.nft` and `weft-firewall.service` (oneshot, before
`network-pre.target`, after `nftables.service`), and the agent's unit has `Requires=weft-firewall.service`; all three
were active, and `nft list table inet weft` showed the chain: replies let through, then TCP to 20000-29999 dropped
unless sent to `127.0.0.0/8` or `::1`. The first deploy failed: git refused the root-owned test repository as the
`weft` user ("dubious ownership"), which only the test's own repository could cause; owned by `weft`, the next deploy
was ready, and `ss` showed `node` on `0.0.0.0:26741`. The router answered at the server's own address (192.0.2.2:80),
200 "Hello from web at /hi"; the app asked there directly timed out (curl exit 28); asked at `127.0.0.1:26741` it
answered 200. With the table deleted by hand, the app answered at 192.0.2.2:26741: the hole the rules close. After
`systemctl restart weft-firewall` it timed out again, and the router still answered. Installed again, `nft list ruleset`
held one `inet weft` table with its two drops, and the app (the same process) kept serving through the router.
`weft-uninstall` said "Weft is off this server", and left no `inet weft` table, no `weft-firewall` unit or
`firewall.nft`, no `weft` user and no app; `/etc/weft`'s self-host files checked unchanged against their sums. Last run
5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: An app's port closed to all but its server: this tree's agent and router as release 0.3.0 installed by the real install script under the systemd stand-in, `weft-firewall` loaded before the agent; a Node app listening on every address answered on the server's own address only while the rules were off, the router and `127.0.0.1` always; a reinstall left one set of rules and the app serving; `weft-uninstall` took the rules off
- Result: Pass (decision 0076)
