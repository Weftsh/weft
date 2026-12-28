# 82. Crons that run a command

A control plane on :4790 with data in memory, and one real agent with its router started under `umask 022` with its
data in `/tmp` (srv_a, 2048 MB, router on 127.0.0.1:8091), running builds and apps in runc ("builds run in containers,
each command held to its limits"). Two repositories in a local git folder (`WEFT_GIT_BASE=file://...`), each a
`python3 server.py` that answers `shop at <path>`: acme/shop, whose platform.json has three crons,

```json
{ "command": "echo tick for $SHOP_NAME at $(date -u +%H:%M:%S)", "schedule": "* * * * *" },
{ "command": "sleep 100; echo slow one done", "schedule": "* * * * *" },
{ "command": "rm server.py && echo removed server.py from the copy; exit 3", "schedule": "*/2 * * * *" }
```

and acme/digest, whose Procfile is `web: python3 server.py` and `cron-digest: * * * * * echo digest from the Procfile,
$(ls server.py)`.

```sh
$W projects create shop --repo acme/shop && $W projects create digest --repo acme/digest
$W env set shop SHOP_NAME Acme --environment production
$W deploy shop && $W deploy digest
$W deployments list shop; $W deployments list digest
# three minutes later
$W logs shop; $W logs digest
curl --noproxy '*' -H 'Host: shop.weft.localhost' http://127.0.0.1:8091/after-crons  # weft-bare-host: own control plane (#1554)
# the agent stopped while a cron ran, then started again
```

Both deploys were ready within seconds, and `weft deployments list shop` named each cron: "runs: a cron running `echo
tick for $SHOP_NAME at $(date -u +%H:%M:%S)` at * * * * *", and the same for the other two; digest's said "runs: a cron
running `echo digest from the Procfile, $(ls server.py)` at * * * * *". From the next minute, `weft logs shop` showed,
from the process `cron`, "$ echo tick for $SHOP_NAME at ...", "tick for Acme at 18:13:00" and "exited with code 0 after
79 ms", once a minute. The slow cron started at 18:13; at 18:14 the logs said "skipped `sleep 100; echo slow one done`:
its last run on this server is still going", and at 18:14:40 "exited with code 0 after 100 s"; it started again at
18:15. At 18:14 (an even minute) the third said "removed server.py from the copy" and "exited with code 3 after 81 ms",
and production still answered `shop at /after-crons`: what a cron removes goes with its copy. digest's cron printed
"digest from the Procfile, server.py" and "exited with code 0" each minute, and digest answered through the router.

The agent was then stopped while the slow cron ran. Its container went as the next agent's runner started, as a build's
does, but its copy of the build and its log stayed in `<data>/runs`; the agent now clears that folder as it starts
(a test holds it), and the next start left it empty. Last run 6 December 2026.

## Last run

- Date: 2026-12-06
- Flow: Crons that run a command: a platform.json app with three command crons and a Procfile app with a `cron-digest` process, on a real agent that runs builds in runc; each minute's tick printed with production's variables and "exited with code 0"; a 100-second cron skipped the next minute because its last run was still going, then said "exited with code 0 after 100 s"; a cron that removed `server.py` from its copy exited with code 3 and production served on; the Procfile's cron ran each minute; `weft deployments list` named each cron's command; an agent stopped mid-run left a copy that the next agent removed as it started
- Result: Pass (decision 0095)
