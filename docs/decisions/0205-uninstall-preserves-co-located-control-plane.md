# 0205: Uninstall preserves a co-located control plane's `/etc/weft`

Date: 2026-12-21. Status: accepted. Adds to decisions 0060 (self-host) and 0063 (removing a server /
`weft-uninstall`).

## Question

`weft-uninstall` already left control-plane files in `/etc/weft` (`control-plane.env`, `token`, and the like)
when taking an agent off a self-hosted box (decision 0063). On weft-sh, the same host also runs
`weft-control-plane`, which reads secrets under `/etc/weft` (for example `WEFT_GITHUB_APP_KEY` →
`/etc/weft/github-app.pem`) and needs the directory `root:weft` `0750` as the agent install left it. Running
`weft-uninstall` there still did `userdel weft` and `chgrp root /etc/weft`. The control plane stayed up until
the next deploy restarted it, then failed with `Permission denied` on the GitHub App key, and automatic
rollback failed the same way until someone ran `chgrp weft /etc/weft` by hand. How does uninstall behave when
the control plane shares the host?

## Decision

- **Detect a co-located control plane** by `/etc/weft/control-plane.env` or
  `/etc/systemd/system/weft-control-plane.service` (the same markers self-host and the hosted deploy use).
- **When either is present**, uninstall still stops and removes the agent, router, runtime, firewall, edge
  units, their settings under `/etc/weft` (`agent.env`, `router.env`, `firewall.nft`), and what they kept under
  `/var/lib/weft`. It does **not** remove the `weft` user or group, does **not** `chgrp root /etc/weft`, and
  does **not** remove control-plane files or the control-plane unit/binary. It heals `/etc/weft` to
  `root:weft` `0750` when the `weft` group still exists.
- **When neither is present**, behaviour is unchanged: `userdel weft`, then `rmdir /etc/weft` or
  `chgrp root /etc/weft` if the folder still has other files.
- **Deploy is defensive:** `.github/deploy/install.sh` (and the rollback path in `deploy.yml`) heals
  `/etc/weft` the same way before restarting `weft-control-plane`, so a host already left in the broken state
  recovers on the next deploy without a hand fix.

## Consequences

- A server that is only an agent is cleaned the same way as before (no `weft` user left, `/etc/weft` gone or
  root-owned).
- Uninstalling the agent on the control-plane host (self-host or weft-sh) cannot strand the control plane's
  secrets behind a missing `weft` group or a `root:root` `0750` directory.
- Tests hold both paths: the call sequence with and without `control-plane.env`, and deploy's heal before
  restart (`WEFT_UNINSTALL_ROOT` / `WEFT_DEPLOY_ETC_WEFT` for the fixtures).
