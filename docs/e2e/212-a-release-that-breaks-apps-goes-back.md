# 212. A release that breaks a server's apps goes back by itself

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

- Date: 2026-12-25
- Flow: a release that breaks a server's apps (decision 0069), as above: 0.2.2 taken from 0.2.0 at 07:39:04, "asked the apps here before a release version="0.2.2" asked=4 answer=2", its first call answered at 07:39:45; both apps said at 07:49:48, the server back on 0.2.0 by 07:50:06 and shop answering 200 again by 07:50:09, the note gone, nap asleep throughout and broken not counted. `weft agents rollout`: "0.2.2 is halted (srv_gxweqyap63vvnkc9 runs 0.2.2, but 2 app(s) that answered before it no longer do)", naming no app; `weft activity`: "srv_gxweqyap63vvnkc9 goes back to the Weft release it ran before 0.2.2", "blog and shop answered before it took 0.2.2, and have not for ten minutes since". Then 0.2.1 from 0.2.0: eleven minutes on, nothing said, the server healthy, nap still asleep. Beside them a build output with a prerendered front page and `allowHeader` empty froze after its minute, a check with the user agent `Weft-Uptime/1` was answered `STALE` and left it frozen, and a visitor woke it
- Result: Pass
