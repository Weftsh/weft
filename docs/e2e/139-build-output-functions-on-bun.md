# 139. Build output functions on Bun

A Build Output API function whose `.vc-config.json` names `runtime: "bun1.x"` runs on Bun, and the output's Node
functions beside it on Node (decision 0159). Bun is fetched once the build has run, beside the package manager.

```sh
# acme/vbunout: package.json whose build runs build.sh, which writes .vercel/output: index.html, and api/runtime and
#   api/again (bun1.x) and api/node (nodejs22.x), each answering {path, on: "Bun <version>" or "Node <version>", pid}
# acme/vbunoutall: the same, with api/runtime and api/other both bun1.x
$W projects create vbunout --repo acme/vbunout && $W deploy vbunout && $W deployments list vbunout
for path in / /api/runtime /api/node /api/again; do r vbunout.weft.localhost $path; done
ps -eo user,pid,args | grep function-host
ls -la /proc/<the Bun child>/root/tmp/weft-bun-*/          # the socket's folder, in the app's own /tmp
kill <the Bun child>; ls /proc/<the Node host>/root/tmp/   # the folder goes with it
r vbunout.weft.localhost /api/runtime                     # a new Bun answers
$W projects create vbunoutall --repo acme/vbunoutall && $W deploy vbunoutall && $W deployments list vbunoutall
for path in / /api/runtime /api/other; do r vbunoutall.weft.localhost $path; done
```

Last run 9 December 2026. Both said "runs on Node 26.14.0 with npm and Bun 1.4.5" and listed their functions, with no
warning. vbunout's `/` served `<h1>Output on Bun and Node</h1>`; `/api/runtime` and `/api/again` answered "Bun 1.4.5"
from the same process (pid 15 in the app's container), `/api/node` "Node v26.14.0" from the host (pid 7). `ps` showed
`nobody node .weft/function-host.mjs` and, from the first Bun request, `nobody bun /weft/build/.weft/function-host.mjs`.
The socket was `functions.sock` in `/tmp/weft-bun-Pa3hLU`, `drwx------ nobody`, in the app's own `/tmp`; once that
Bun was killed the folder was gone, and the next `/api/runtime` answered "Bun 1.4.5" from a new process (pid 23) with a
new folder. vbunoutall's functions both answered "Bun 1.4.5" from one `nobody bun .weft/function-host.mjs` (pid 7),
with no Node process. The features left no `weft-bun-*` folder in the agent's `/tmp`, the process runtime stopping
each app with `TERM`.

## Last run

- Date: 2026-12-09
- Flow: Build output functions on Bun (decision 0159): acme/vbunout, a build output whose `.vc-config.json` files give `api/runtime` and `api/again` to Bun (`bun1.x`) and `api/node` to Node, runs a function host on Node that hands the Bun functions to one Bun beside it, in a 0700 folder of the app's own `/tmp`, removed when that Bun stops and started again on the next request; acme/vbunoutall, every function on Bun, runs one host on Bun; Bun fetched once the build has run
- Result: Pass
