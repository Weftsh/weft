# 11. A server over SSH

Run an `sshd` on :2222 with a `deploy` user, then, against a control plane with `WEFT_SSH_PRIVATE_ADDRESSES=1` (as
`up.sh` starts it: 127.0.0.1 is not a public address), `weft servers connect 127.0.0.1 --user deploy --port 2222`, add
the printed key, and `weft servers install <id>`: in a container without systemd it installs nothing and says
what to change (systemd, root or passwordless sudo). Until it is installed, `weft servers list` shows the server as not installed
with the command that adds its key under it, so the key can be found again (last checked 3 December 2026).

Then the supported systems (decision 0091): the same sshd started in a mount namespace (`unshare -m`) that binds
another `/etc/os-release` over the sandbox's (Ubuntu 24.04.5), a tmpfs with `system/` over `/run/systemd`, and a
stand-in `systemctl` that says a systemd version, logged into as root with the server's key, against a control plane
in memory on :4790. Ubuntu 22.04.5 with systemd 249 was refused (exit 6) with `do-release-upgrade` and "systemd is
249: Weft needs systemd 254 or later"; Debian 12 (bookworm) with 252 with "upgrade it to Debian 13 (trixie)" and the
same for 252; Ubuntu 24.04 with systemd 252 with the systemd line alone; `weft servers list` kept it not installed.
`install/self-host.sh` in the same namespaces said the same three, word for word, and exited 1 before installing
anything; on the sandbox as it is (systemd 255) it passed the check and stopped at "say which release to install"
(last run 6 December 2026).

## Last run

- Date: 2026-12-06
- Flow: Connect a server over SSH; the install's preflight says what to change, Ubuntu 22.04, Debian 12 and a systemd older than 254 included, and self-host's says the same
- Result: Pass (the install itself needs systemd)
