# 150. A private project is not checked from outside

The stack of flow 149, the control plane restarted on this build, shop private since flow 142.

```sh
$W uptime shop     # three minutes on: the newest check is the one before the restart
$W uptime site     # a check every minute
```

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: A private project is not checked from outside (decision 0167): on `up.sh`'s stack, `weft uptime shop` (private since flow 142) had read "up" for 383 checks, every one the router's 404 for a name it does not serve to visitors; with the control plane on this build from 10:21:40, shop's newest check stayed 10:21 while site's were made at 10:22, 10:23 and 10:24 (200). `weft uptime shop` still shows the checks made before, and says it is checked from outside, still to change
- Result: Pass
