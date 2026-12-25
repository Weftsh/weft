# 19. A cloud account, through a Hetzner stand-in

`tools/e2e/up.sh` starts `tools/e2e/cloud.mjs` on :4702, which answers the three calls Weft makes to Hetzner's API
(create, list by label, delete) in memory, and points the control plane at it with `WEFT_HETZNER_API_URL`; it answers
DigitalOcean's and Vultr's the same way (`WEFT_DIGITALOCEAN_API_URL`, `WEFT_VULTR_API_URL`, flow 80). The servers it
makes never boot, so they stay provisioning; everything up to that is Weft's own code.

```sh
umask 077; [ -f $E/hcloud-token ] || openssl rand -hex 16 > $E/hcloud-token
HCLOUD_TOKEN=bad-token $W clouds connect hetzner --region fsn1 --max-servers 2   # 3: the provider refused the token
HCLOUD_TOKEN=$(cat $E/hcloud-token) $W clouds connect hetzner --region fsn1 --max-servers 2
$W clouds scaling hetzner dry-run
$W servers create hetzner && $W servers create hetzner    # srv_… in hetzner fsn1 at 203.0.113.1, then .2
$W servers create hetzner                                 # 6: at its limit of 2
$W clouds disconnect hetzner                              # 6: destroy them first
$W servers destroy <id>                                   # each; once more: 5, no such server
$W clouds disconnect hetzner                              # its token is forgotten
```

The refused token said "the provider refused the token: unable to authenticate" (Hetzner's words, passed on);
`servers list` showed each new server as provisioning at `hetzner fsn1`; `clouds list` named both under hetzner
with scaling `dry-run`; the activity log listed connect, scaling and both creates as the operator's. Last run 3
December 2026.

## Last run

- Date: 2026-12-03
- Flow: A cloud account, through a Hetzner stand-in: a refused token, connect, dry-run, servers made up to the limit and no further, disconnecting refused while they run, destroyed, disconnected
- Result: Pass
