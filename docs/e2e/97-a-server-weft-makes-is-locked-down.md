# 97. A server Weft makes is locked down

With `tools/e2e/cloud.mjs` on :4792 and a control plane in memory on :4790 pointed at it (`WEFT_HETZNER_API_URL`),
the stand-in keeping the user data each server is made with (`GET /stand-in/servers/<id>/user-data`, which holds the
agent's token: kept in a file only root reads, never printed):

```sh
HCLOUD_TOKEN=e2e-hetzner $W clouds connect hetzner --region fsn1 --max-servers 1
$W servers create hetzner && $W servers list          # srv_… provisioning, hetzner fsn1
curl -H 'Authorization: Bearer e2e-hetzner' http://127.0.0.1:4792/stand-in/servers/1/user-data > user-data
$W servers connect 192.0.2.10 && $W servers install-script <id> --json > connected.json   # for comparison
```

The user data (17,539 bytes) named `table inet weft_lockdown` four times. Its lines from the app ports' rules up to the
firewall's unit (75 lines, nothing secret in them) ran with the router's ports at 80 and 443, as root, in a network
namespace joined to the machine by a virtual cable, with tmpfs over `/etc/weft`, `/etc/ssh/sshd_config.d`,
`/etc/apt/apt.conf.d` and `/etc/sysctl.d` in a mount namespace of its own, and `apt-get`, `systemctl` and `sysctl`
standing in to record what they were asked; then `nft -f /etc/weft/firewall.nft`, as the firewall's unit runs it. Both
tables, `weft` and `weft_lockdown`, loaded. With listeners on 22, 80, 443, 25000, 5432 and 9100 in the namespace, from
outside 22, 80 and 443 answered and the other three did not; 25000 answered on the namespace's own loopback, as the
router reaches an app. `sshd -T`, reading the machine's own `sshd_config` with the drop-in, said `passwordauthentication
no`, `kbdinteractiveauthentication no`, `permitrootlogin without-password`, `maxauthtries 3` and `allowtcpforwarding no`;
`sshd -t` had passed, so `systemctl try-reload-or-restart ssh.service` was asked. `apt-config dump` read
`Unattended-Upgrade "1"` and `Automatic-Reboot "false"`. Also asked: `apt-get install -y -qq unattended-upgrades`,
`sysctl -q -p /etc/sysctl.d/60-weft.conf` and `systemctl start --no-block apt-daily.service apt-daily-upgrade.service`.
The machine's own `sshd_config.d` and `sysctl.d` were as before. The connected server's script named none of the
lockdown's files or `WEFT_LOCKDOWN`, and `weft_lockdown` only in `weft-uninstall`, which deletes the table. Last run 7
December 2026.

## Last run

- Date: 2026-12-07
- Flow: A server Weft makes is locked down (decision 0108): `weft servers create hetzner` through a stand-in that keeps the user data; its first boot's firewall and lockdown run in a network namespace standing in for the new server: the app ports' table and `weft_lockdown` loaded, 22, 80 and 443 answering from outside and an app port, Postgres's and 9100 not, the app port answering on the server's own loopback; sshd taking the drop-in over the host's real file (no passwords, root by key, three tries), apt reading daily upgrades and no restart, the first updates started; a connected server's script with none of it but `weft-uninstall`'s line
- Result: Pass (decision 0108)
