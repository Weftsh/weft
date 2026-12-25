# 163. A self-hosted Weft upgraded and put back

Running the self-host script again with `WEFT_VERSION` naming a release moves the control plane, this server's agent
and its router to it, newer or older, and no visitor is refused (decision 0175). It needs a fresh server, as the timed
part does, so it runs on GitHub's runners:

```sh
gh api -X POST repos/Weftsh/weft/actions/workflows/heavy.yml/dispatches -f ref=<branch> -f "inputs[suites]=timed"
```

Or on a fresh Ubuntu server of your own, from a checkout: `tools/timed-test.sh build && sudo tools/timed-test.sh
self-host`. Read each `timed (self-host, ...)` job's log: the time to upgrade and to go back, and how many visitors were
answered and not.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: A self-hosted Weft upgraded and put back with one command each, every visitor answered (decision 0175): the heavy suite's timed part on GitHub's runners (run 48644358457, on 9653988), on a fresh ubuntu-latest and a fresh ubuntu-24.04-arm runner, `tools/timed-test.sh build` having published this tree as releases 0.0.2 and 0.0.1, each signed. Self-hosted on 0.0.1 in 198.7 s (x86) and 43.1 s (arm64), a site deployed from a folder; then, with a visitor every 20 ms, `self-host.sh` run again with `WEFT_VERSION=0.0.2`: within 26.1 s (x86) and 29.7 s (arm64) `weft agents rollout` named 0.0.2, the server read online on 0.0.2, `current` led to 0.0.2 and the router's process ran 0.0.2's `weft-router`. Run again with `WEFT_VERSION=0.0.1`: all of it back on 0.0.1 in 26.0 s and 29.6 s, the site answering to the same operator's token. Visitors answered: 2478 of 2478 (x86), 2796 of 2796 (arm64). Both logs then said "FAILED at line 110" in a run that passed: the script's cleanup killed the visitor loop, which had already left, and `set -E` handed that `kill` to the ERR trap. After a fix the cleanup drops the trap first
- Result: Pass, after a fix
