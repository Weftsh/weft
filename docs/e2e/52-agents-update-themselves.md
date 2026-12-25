# 52. Agents update themselves

A control plane on the stack's Postgres (database `weft_au7`, so it keeps its server across restarts) on :4795, restarted
by `up.sh <version>` to name each release (`WEFT_RELEASE_VERSION`, `WEFT_RELEASES_URL=http://127.0.0.1:4798`). An Ed25519
key made for the run with `openssl genpkey -algorithm ed25519` stands for Weft's, and another for someone else's; the
run's folder is 0700 and the keys and tokens in it 0600, never printed. 0.2.0 and 0.2.1 are this tree's agent and router
built with `WEFT_VERSION` and `WEFT_RELEASE_PUBLIC_KEY` set to the run key's public half; 0.2.2's agent is a script that
says "this release does not start" and exits 1, beside 0.2.1's router; 0.2.3 is 0.2.1 signed with the other key. Each is
published as the Release workflow publishes it (`publish.sh`: the archive, `SHA256SUMS`, and `SHA256SUMS.sig` made by
`openssl pkeyutl -sign -rawin`) and served by `python3 -m http.server`. `tools/e2e/systemctl` stands in for systemd.

```sh
./up.sh 0.2.0
weft --json servers connect 127.0.0.1                    # srv_vmx2nm3171pdzmy9
weft servers install-script srv_vmx2nm3171pdzmy9 | PATH=$STAND_IN:$PATH bash
./up.sh 0.2.1; weft servers list; weft agents rollout
./up.sh 0.2.2; weft agents rollout
./up.sh 0.2.0; weft agents halt
./up.sh 0.2.3; weft agents rollout
PATH=$STAND_IN:$PATH weft-uninstall
```

The install unpacked 0.2.0 into `/var/lib/weft/releases/0.2.0` with `current` pointing at it, removed an older install's
`/usr/local/bin/weft-agent`, and put the watchdog at `/usr/local/lib/weft/agent-trial` (root's, 0755); the agent's unit
has `StartLimitIntervalSec=0`, the watchdog as `ExecStartPre` and `ExecStart=/var/lib/weft/releases/current/weft-agent`.
Both ran as `weft` from 0.2.0, and the agent said "this agent takes the releases Weft signs, as the control plane names
them". Named 0.2.1, it was running it 28 s later: `took a release: stopping for it to start, the apps keep serving
version="0.2.1"`,
the stand-in starting it again (the watchdog counting the trial's first start), `current` at 0.2.1, `previous` at
0.2.0, the process's executable under 0.2.1 and `trial` gone once its claim was answered; the router stayed on 0.2.0,
and `weft agents rollout` said "0.2.1 reaches every server: 1 of 1 server(s) run it". Named 0.2.2, the
agent took it and the stand-in started it three times, each saying "this release does not start"; on the fourth start
the watchdog said "release 0.2.2 was started three times and never called in: went back to 0.2.1", the agent ran 0.2.1
again, and 33 s after the control plane named 0.2.2 the rollout read "0.2.2 is halted (srv_vmx2nm3171pdzmy9 did not run
0.2.2: it was started three times and never called in)". `went-back` stayed until a claim carrying it was answered, then
went. Taking 0.2.2 had pruned 0.2.0, leaving 0.2.1 and 0.2.2. Named 0.2.0 again, the server took it and called in (0.2.2
pruned); `weft agents halt` answered "0.2.0 is halted (halted with `weft agents halt`)", and 41 s later the agent said
"went back to the release before, as the control plane said" and ran 0.2.1, with no `previous` left. Named 0.2.3, the
rollout halted within 5 s: `did not move error="http://127.0.0.1:4798/v0.2.3/SHA256SUMS is not signed with Weft's
release key"`, nothing of 0.2.3 kept and the agent still 0.2.1. `weft-uninstall` stopped both, removed `/var/lib/weft`,
`/usr/local/lib/weft`, both units and the `weft` user, and `/etc/weft`'s self-host files checked unchanged against their
sums. As 0.2.1 first started the agent said "cannot keep apps.json: No such file or directory": two of its threads had
saved it at once through the same temporary file. They now take turns, a test of eight threads saving
together failing without that, and a torn file can no longer leave the next agent nothing to take over. Last run 4
December 2026.

## Last run

- Date: 2026-12-04
- Flow: Agents update themselves: a server installed by its script under the stand-in for systemd, its agent and router 0.2.0 started from `/var/lib/weft/releases/current` as `weft`, releases signed with a key made for the run and served over HTTP; 0.2.1 named, checked, taken, started again and called in on, 0.2.0 kept to go back to; 0.2.2, whose agent will not start, started three times and then put back to 0.2.1 by the watchdog, the rollout halted saying why, 0.2.0 pruned; 0.2.0 taken and then `weft agents halt`, the server back on 0.2.1; 0.2.3, signed with another key, refused with nothing kept and the rollout halted; `weft-uninstall` taking the releases and the watchdog away and leaving `/etc/weft`'s self-host files as they were
- Result: Pass (decision 0069), after a fix: two of the agent's threads saving `apps.json` at once could tear it, and one said "cannot keep apps.json" as 0.2.1 started
