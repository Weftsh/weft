# 199. An app moves off a full server onto an empty one to even them out

## Last run

- Date: 2026-12-23
- Flow: An app moves off a full server onto an empty one to even them out (decision 0246): the e2e stack on Postgres (`WEFT_RUNTIME=processes WEFT_E2E_MEMORY_MB=1024 WEFT_E2E_HTTPS=1 WEFT_PUBLIC_ADDRESS=127.0.0.1 tools/e2e/up.sh`), shop and site filling srv_a, and srv_b (2048 MB), a second real agent and router at 127.0.0.2, empty; Hetzner's stand-in connected with `--max-servers 2`. In `dry-run` the activity said "would move an app off srv_a to srv_b" and nothing moved. Turned on at 14:26:30, by 14:27:00 "moving shop's production from srv_a to srv_b", "srv_a has 100% of its memory set aside and srv_b 0%: moving an app evens them out"; by 14:27:12 it was handed over (512/1024 and 512/2048 MB). Both apps were asked every second for 7.5 minutes, at srv_a's router throughout and at whichever address Weft's DNS gave: all 456 requests each at srv_a and all 453 each by DNS were answered 200, shop's slowest in 10.2 s, held while it changed servers. Past the cooldown nothing else moved
- Result: Pass
