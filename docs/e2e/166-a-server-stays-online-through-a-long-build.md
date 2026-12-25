# 166. A server stays online through a long build

A server's agent claims nothing while it builds, and renews the build's lease every ten seconds; each renewal counts as
its server calling in (decision 0074). On `up.sh`'s stack (`source tools/e2e/env.sh`), make a repository whose build
takes longer than a minute (`$E/work/slowbuild`, a `vercel.json` with `"buildCommand": "sleep 90 && echo built"` and
`"outputDirectory": "public"`, cloned bare into `$E/git/acme/slowbuild.git`), then:

```sh
$W projects create slowbuild --repo acme/slowbuild && $W deploy slowbuild
$W servers list            # every 5 s until the build is ready: srv_a online throughout
$W activity                # no "srv_a went offline"
```

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: A server stays online through a build longer than a minute (decision 0074): on `up.sh`'s stack, project slowbuild from a repository whose `vercel.json` builds with `sleep 90`. With the control plane built before this change, srv_a, polled every 5 s with `weft servers list`, read online until 50 s into the build and offline from 55 s until the build ended at 91 s, and the activity log said "srv_a went offline: its apps keep serving as they were, and deploys to it wait until it is back" 58 s in, then "back online after 2 minutes". The control plane restarted on this build with the same settings: the same build of 90 s, srv_a read online at every poll, its last call moving every 10 s with each renewal of the build's lease, and nothing went into the activity log
- Result: Pass, after a fix
