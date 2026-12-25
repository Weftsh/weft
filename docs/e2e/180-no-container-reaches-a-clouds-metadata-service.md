# 180. No container reaches a cloud's metadata service

A cloud's metadata service, at 169.254.169.254 (and `fd00:ec2::254` on AWS, `fd20:ce::254` on Google Cloud), hands
whoever asks a Weft-made server's user data, with its agent key, or a brought server's instance credentials. Each
container's network refuses it, and an agent taking over apps an earlier one started refuses it to them as well. A
project whose build and server each try a TCP connect to it, nothing sent and nothing read:

```sh
cat ask.js       # net.connect({ host: "169.254.169.254", port: 80 }): prints "metadata reached" or the error's code
. tools/e2e/env.sh
$W projects create meta --repo acme/meta && $W deploy meta && ready meta
$W servers drain srv_b                     # meta moves to srv_a, whose apps run in runc
r meta.weft.localhost /                    # meta: metadata reached (the agent before this build)
$W run meta 'node ask.js'                 # metadata reached
kill -TERM <srv_a's agent>                 # 15:04:39, gone at 15:04:55; this build's agent started on the same folder
# meta's app, the same pid 20: "pid 20 metadata reached" at 15:04:56, then "pid 20 metadata EACCES" from 15:04:58
r meta.weft.localhost /                    # meta: metadata EACCES
$W run meta 'node ask.js'                 # metadata EACCES; DNS through 169.254.1.1 and registry.npmjs.org still answer
$W deploy meta && ready meta               # its build: metadata EACCES; its app: EACCES
nsenter --target <a holder> --net ip route # 14 "prohibit" routes in 169.254.0.0/16, and 169.254.0.0/16 dev eth0 kept
$W servers undrain srv_b
```

A server that runs apps as plain processes (`WEFT_RUNTIME=processes`) gives them no network of their own, and its apps
still reach the service (srv_b, above); decision 0179 says so.

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: No container reaches a cloud's metadata service (decision 0179): the e2e stack as for 177, with project meta (acme/meta, a bare repository on the stack) whose build runs `node ask.js` and whose server answers and logs every 3 s, each by a TCP connect alone to 169.254.169.254:80, which something answers in this sandbox (a Firecracker VM). On the agents before this build: on srv_b (plain processes) its build, its app, `weft run meta 'node ask.js'` and a request through the router all said "reached". srv_b drained, meta moved to srv_a (apps in runc): its build (15:04:08), its app (pid 20 in its container), the router (`meta: metadata reached`) and `weft run` all said "reached" too. srv_a's agent was sent SIGTERM at 15:04:39, gone at 15:04:55, and this build's agent started on the same data folder: it took meta over, logged no "could not refuse metadata again", and the same process (pid 20) logged "reached" at 15:04:56 and "EACCES" from 15:04:58 on. The router then answered `meta: metadata EACCES`, `weft run` printed `metadata EACCES`, and busy, shop and hot answered 200. In `weft run`, DNS still answered (`getent hosts registry.npmjs.org` through nameserver 169.254.1.1) and registry.npmjs.org answered 200. A redeploy's build said `metadata EACCES` (15:05:20), as did its app. Each of srv_a's four networks held 14 prohibit routes and kept its own `169.254.0.0/16` route. srv_b, undrained, was back online with nothing on it.
- Result: Pass
