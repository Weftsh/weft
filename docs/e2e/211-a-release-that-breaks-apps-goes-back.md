# 211. A release that breaks a server's apps goes back by itself

A server installed by its script under the stand-in for systemd, as in flow 52, its agent's apps as plain processes
(`WEFT_RUNTIME=processes` in `/etc/weft/agent.env` in place of `WEFT_RUNTIME_SOCKET`, where no container runs). Three releases
signed with one key made for the run, all of this tree, as `tools/walk/releases.sh` makes them: 0.2.0, with the control plane
and `weft` too; 0.2.1; and 0.2.2, whose router answers 502 to every request (one line put first in `handle` of
`bins/router/src/serve.rs`, in a copy of the tree). 0.2.0's four programs stand in `target/rel020`.

```sh
python3 -m http.server 4799 --bind 127.0.0.1 --directory <out>/www &
export WEFT_E2E_PROFILE=rel020
up() { FREEZE_MINUTES=1 WEFT_E2E_SRV_A=0 WEFT_RELEASES_URL=http://127.0.0.1:4799 WEFT_RELEASE_VERSION=$1 tools/e2e/up.sh; }
tools/e2e/down.sh --wipe; up 0.2.0; . tools/e2e/env.sh
$W servers connect 127.0.0.1; $W servers install-script <id> | PATH=$PWD/tools/e2e:$PATH bash
# shop and blog, which answer; broken, which answers 500; nap, with `projects update nap --freeze-production 1`
$W deploy shop --folder <folder>    # and the others; then wait until nap is asleep
up 0.2.2                            # and look at releases/answered, `current`, `weft agents rollout`, `weft activity`
up 0.2.1                            # the same with a good one, for more than ten minutes
PATH=$PWD/tools/e2e:$PATH weft-uninstall
```

`/var/lib/weft/releases/answered` names shop and blog alone, by their projects' ids, before `current` moves. With 0.2.2 every
app answers 502 once its router has taken over; ten minutes after the first look that got no answer the server is back on
0.2.0, its apps answer, the note is gone and nap is still asleep. With 0.2.1 the note's apps are never `said`.

## Last run

