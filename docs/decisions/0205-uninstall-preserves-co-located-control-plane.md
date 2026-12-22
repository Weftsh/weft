# 0205: Uninstall preserves a co-located control plane's `/etc/weft`

Date: 2026-12-21. Status: accepted. Adds to decisions 0060 (self-host) and 0063 (removing a server /
`weft-uninstall`). Hardened the same day: heal and verify the **whole** `/etc/weft` tree, not only the
top directory, and fail loud after deploy if ownership/mode drifted. Changed 21 December 2026, once more: the control
plane's own files are no longer given to the group `weft` (last section), which narrows the two bullets that say so.

## Question

`weft-uninstall` already left control-plane files in `/etc/weft` (`control-plane.env`, `token`, and the like)
when taking an agent off a self-hosted box (decision 0063). On weft-sh, the same host also runs
`weft-control-plane`, which reads secrets under `/etc/weft` (for example `WEFT_GITHUB_APP_KEY` →
`/etc/weft/github-app.pem`) and needs the directory `root:weft` `0750` as the agent install left it. Running
`weft-uninstall` there still did `userdel weft` and `chgrp root /etc/weft`. The control plane stayed up until
the next deploy restarted it, then failed with `Permission denied` on the GitHub App key, and automatic
rollback failed the same way until someone ran `chgrp weft /etc/weft` by hand. How does uninstall behave when
the control plane shares the host? And how does deploy refuse a drifted tree?

## Decision

- **Detect a co-located control plane** by `/etc/weft/control-plane.env` or
  `/etc/systemd/system/weft-control-plane.service` (the same markers self-host and the hosted deploy use).
- **When either is present**, uninstall still stops and removes the agent, router, runtime, firewall, edge
  units, their settings under `/etc/weft` (`agent.env`, `router.env`, `firewall.nft`), and what they kept under
  `/var/lib/weft`. It does **not** remove the `weft` user or group, does **not** `chgrp root /etc/weft`, and
  does **not** remove control-plane files or the control-plane unit/binary. It heals the **whole** `/etc/weft`
  tree when the `weft` group still exists: `chown -R root:weft`, directories `0750`, and `chmod o-rwx` on files
  (never world-readable; does not loosen owner-only secrets such as `0600` `token`).
- **When neither is present**, behaviour is unchanged: `userdel weft`, then `rmdir /etc/weft` or
  `chgrp root /etc/weft` if the folder still has other files.
- **Deploy is defensive and fail-loud:** `.github/deploy/etc-weft.sh` (sourced by `install.sh`, and run from
  `deploy.yml` after upload and on rollback) heals the same tree before restarting `weft-control-plane`, then
  **verifies** it (`stat` owner/group/mode, no world-readable paths, readable by `weft` where group-read
  applies). Verify exits non-zero with a clear diagnostic if `/etc/weft` drifted; deploy must not rely only on
  silent `2>/dev/null || true` heals. `cargo xtask` holds `deploy.yml` / `etc-weft.sh` / `install.sh` to those
  needles.

## Consequences

- A server that is only an agent is cleaned the same way as before (no `weft` user left, `/etc/weft` gone or
  root-owned).
- Uninstalling the agent on the control-plane host (self-host or weft-sh) cannot strand the control plane's
  secrets behind a missing `weft` group, a `root:root` directory, or a world-readable / wrong-mode subtree.
- A deploy that leaves `/etc/weft` wrong fails the post-deploy smoke check instead of restarting into
  `Permission denied`.
- Tests hold both paths: a multi-file `/etc/weft` tree (subdirs + several secrets) after uninstall, deploy's
  heal before restart, and the fail-loud verify script (`WEFT_UNINSTALL_ROOT` / `WEFT_DEPLOY_ETC_WEFT`).

## Changed 21 December 2026: the control plane's secrets are not weft's

The uninstall and the deploy's heal gave the whole tree to group `weft`, so that no heal could take the App's key from
the control plane again. That group is the agent's and the apps', and none of the control plane's files are theirs to
read. So:

- **Who reads what.** The folder and those in it stay `root:weft` `0750`, and `agent.env`, `router.env` and
  `firewall.nft` stay in `weft`'s group. Every other file is the control plane's.
- **The deploy asks systemd whom the control plane runs as** (`systemctl show -p User -p Group weft-control-plane`).
  Where that is a user in a group of its own, which `weft` is not in, the heal gives the control plane's files to that
  group, their modes as they were, and verify fails when one is left in `weft`'s. A process of that unit reads them by
  that group, so no deploy can take them from it, whatever it is called.
- **Where it runs as `weft` or in its group, nothing changes** but a line in the deploy's log that says so: `weft`'s group
  is then how it reads them. Closing it takes a change on the host, once, below.
- **Where systemd does not say, each file keeps the group it has** (changed 22 December 2026). The whole tree went to
  `weft`'s group then too, so one deploy during which systemd did not answer handed the agent's group what an earlier one
  had kept from it. Now that deploy puts right the folders and the agent's own files, leaves the rest whose they were,
  which is how the control plane has been reading them, and says so in its log. A file put there by hand in a group the
  control plane cannot read waits for the next deploy, or stops the control plane's restart, which goes back by itself.
  `cargo xtask check` refuses any other script that gives a whole tree to `weft`'s group
  (`xtask/src/security/root_scripts.rs`).
- **The uninstall heals the folder `/etc/weft` alone, and leaves the files in it as they are.** What locked the control
  plane out was the folder's own group, which an uninstall from before this decision took from it; no file needed
  putting right. And an uninstall cannot know which group reads them: a self-hosted control plane runs as
  `weft-control-plane`.

### Giving a control plane a user of its own

What its unit says is not in this repository. Read it first, on the host:

```sh
systemctl show -p User -p Group -p SupplementaryGroups weft-control-plane; id weft
```

When `User` is neither `weft` nor empty, and `Group` is empty or names a group `id weft` does not list, there is nothing
to do: the next deploy's heal closes it. Otherwise, as root (a database named by a socket path signs in as the system's
user, so `WEFT_DATABASE_URL` must give a user and a password first):

```sh
id weft-control-plane 2>/dev/null || useradd --system --no-create-home --shell /usr/sbin/nologin weft-control-plane
mkdir -p /etc/systemd/system/weft-control-plane.service.d
cat > /etc/systemd/system/weft-control-plane.service.d/user.conf <<'UNIT'
[Service]
User=weft-control-plane
Group=weft-control-plane
SupplementaryGroups=weft
UNIT
chown root:weft-control-plane /etc/weft/control-plane.env /etc/weft/*.pem
chmod 0640 /etc/weft/control-plane.env /etc/weft/*.pem
systemctl daemon-reload && systemctl restart weft-control-plane
curl -fsS http://127.0.0.1:4700/healthz && journalctl -u weft-control-plane -n 30 --no-pager
```

`SupplementaryGroups=weft` is what lets it through `/etc/weft`; `weft` is in no group of the control plane's, which is
what keeps the apps out. To go back: remove `user.conf`, `chown root:weft` the same files, `daemon-reload`, restart.
