# 41. The install script on a server

The release of flow 40, rebuilt with the new script and served on :4799, a control plane in memory on :4790 told
to send servers there (`WEFT_RELEASES_URL=http://127.0.0.1:4799`), and python3 serving on port 80 as an existing
web server would. `tools/e2e/systemctl` stands in for systemd, which this sandbox lacks: it starts each unit as its
`User`, with its environment files and its ambient capabilities (through `setpriv`). Since flow 52 it also runs a
unit's `ExecStartPre` before each start, starts it again `RestartSec` after it ends when `Restart=always`, and on stop
signals the main process alone when `KillMode=process`, as systemd does for the agent; flow 52's install went through it.

```sh
weft --json servers connect 127.0.0.1                     # srv_e2rp5shbmm8cvt9m
weft servers install-script srv_e2rp5shbmm8cvt9m | PATH=$STAND_IN:$PATH bash
weft servers list
pkill -f "^python3 -m http.server 80 "; weft servers install-script srv_e2rp5shbmm8cvt9m | PATH=$STAND_IN:$PATH bash
# one byte of weft-0.1.0-rc.1-x86_64-unknown-linux-musl.tar.gz changed
weft servers install-script srv_e2rp5shbmm8cvt9m | PATH=$STAND_IN:$PATH bash
```

The first install took 11 s and said `port 80 is held by python3, so Weft's router takes 8081 instead` (8080 is the
stack's router), then that the router listens on 8081 and 443 and what to forward to it, `/.well-known/acme-challenge/`
included. `ss` showed `weft-router` on 0.0.0.0:8081 and 0.0.0.0:443, both processes ran as `weft`, `router.env`
held the two ports, `agent.env` (0640, root:weft) told the agent `WEFT_ROUTER_URL=http://127.0.0.1:8081`, and
`weft servers list` showed the server online with agent `0.1.0-rc.1`. With port 80 freed, the second install kept
8081 and 443 and restarted both (new process ids). With the agent archive changed it said `weft-0.1.0-rc.1-...tar.gz
does not match http://127.0.0.1:4799/v0.1.0-rc.1/SHA256SUMS: nothing was installed`, exited 1, and the installed
`weft-agent` kept its time. Last run 4 December 2026.

## Last run

- Date: 2026-12-04
- Flow: The install script on a server, under a stand-in for systemd (`tools/e2e/systemctl`): with python3 holding port 80, the router given 8081 (8080 being the stack's) and 443, saying which program held 80 and what to forward; the agent and router running as `weft`, the router binding 443 through its ambient capability, the agent telling the router's port to itself and calling in as `0.1.0-rc.1`; installed again with 80 free, the ports kept and both services restarted; a release whose agent archive changed by one byte refused, the installed agent untouched
- Result: Pass (decision 0060)
