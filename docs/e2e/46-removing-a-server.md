# 46. Removing a server

The stack's control plane on Postgres, given the release of flow 40 (`WEFT_RELEASES_URL=http://127.0.0.1:4799`), and a
real sshd on 127.0.0.1:2222 that lets root in by key alone, with `tools/e2e/systemctl` first on its sessions' `PATH`
(`SetEnv`) and `/run/systemd/system` made for the install's check, both because this sandbox has no systemd. This
machine still held flow 42's self-hosted control plane settings in `/etc/weft` (`control-plane.env`, `token`, `server`).

```sh
weft --json servers connect 127.0.0.1 --port 2222 --user root --keep-key   # its key added to sshd's authorized keys
weft servers install srv_18bgw9603gc3rsav                       # over SSH, pinning the host key
setpriv --reuid weft --regid weft --clear-groups sleep 3600 &   # an app that outlives its agent, as apps do
weft servers remove srv_18bgw9603gc3rsav
weft servers list; weft servers install-script srv_18bgw9603gc3rsav; weft servers remove srv_18bgw9603gc3rsav
```

The install took 8 s and the server came online with agent and router as `weft`. With the server's key the agent's
routes answered 200. `weft servers remove` took 1.7 s: "Removed srv_18bgw9603gc3rsav and took Weft off it." Afterwards
`weft` ran nothing and no longer existed; `/var/lib/weft`, the agent's and router's settings, units and binaries and
`weft-uninstall` itself were gone; `/etc/weft` stayed, owned by root again, its self-host files byte for byte as they
were. The server listed as `removed`; its key got 403 "srv_18bgw9603gc3rsav was removed from its team: Weft no longer
answers its agent or hands it anything" from routes, storage and claim, and an agent started with it said so on every
turn; `install-script` exited 5 (Weft forgot its key) and removing it again exited 6, "was removed already".

A second server installed the same way, then sshd stopped: removing it exited 0, said "its agent is answered no more"
and "Weft could not take itself off srv_dvjm5mczxdgn3fep (could not reach the server over SSH: 127.0.0.1:2222:
Connection refused (os error 111)): run `sudo weft-uninstall` on it", and its still running agent's key got 403. The
`weft-uninstall` the install left there, run by hand, took 2 s and left the machine as the first removal did. A server
connected but never installed, removed through `weft mcp`'s `remove_server`, answered `taken_off: false` and listed as
`removed`, its agent `-` and last seen `never` (it first read "499002h ago", the epoch its record keeps for never). srv_a, running shop and probe, was refused with exit 6, "srv_a runs 3 app(s) ... it is kept", and kept
serving.

Before this run, `weft-uninstall` removed all of `/etc/weft`: on a self-hosted box that is the control plane's
`WEFT_SECRET_KEY`. It now removes only what the install made, and `self-host.sh` connects a removed server afresh.

The same from the dashboard, signed in as monalisa, at 1280 px and at 390 px: Servers, "Add a server", connect
`root@127.0.0.1:2222`, add the key it shows, "Install over SSH", then "Remove" on its row, typing its id. At 1280 px
the install answered in 3.8 s and removing said "Removed srv_cbabx6y9dg1rate4 and took Weft off it.", the row gone.
At 390 px, with sshd stopped before removing, it said "Removed srv_rtmvnaeh3pkymtf2: its agent is answered no more.
Weft could not take itself off srv_rtmvnaeh3pkymtf2 (could not reach the server over SSH: 127.0.0.1:2222: Connection
refused (os error 111)): run `sudo weft-uninstall` on it", the command drawn as code; `weft-uninstall` run there by
hand took Weft off and left `/etc/weft`'s self-host files as they were. Neither width scrolled sideways or logged an
error. The first try blanked the page right after "Install over SSH" had worked: the API leaves `warnings` out when
there are none and the page read them as always there. The SDK's types now mark every field the API may leave out as
optional, held by a test against the contract.
Last run 4 December 2026.

## Last run

- Date: 2026-12-04
- Flow: Removing a server: one installed over SSH removed with `weft servers remove`, Weft taken off it and `/etc/weft`'s self-host files left as they were; its key refused afterwards; one whose SSH is down removed all the same, told to run `weft-uninstall`; one never installed removed through MCP; a server still running apps refused; the same from the dashboard at 1280 and 390 px
- Result: Pass (decision 0063), after two fixes (`weft-uninstall` removed all of `/etc/weft`; the dashboard blanked after an install that worked)
