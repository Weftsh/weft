# 142. Every app in a network of its own

Each app process, build and one-off command runs in a network pasta makes for it (decision 0166): it reaches its own
port, the internet (through the server's proxy, where it has one) and DNS, and nothing else on the server's loopback.

```sh
# two projects from acme/isoprobe, a Node server whose /fetch?url=... curls the URL from inside the app
r isoa.weft.localhost /port; r isob.weft.localhost /port
r isob.weft.localhost "/fetch?url=http://127.0.0.1:<isoa's port>/"     # and the router, the control plane, itself
$W run isob 'curl ... 127.0.0.1:<each port>; curl https://registry.npmjs.org/-/ping; getent hosts ...'
$W deploy isodeps                                                       # a pnpm build, on the agent's proxy
tools/vm-test.sh build && tools/vm-test.sh ubuntu-24.04                 # an installed server: the runtime service's apps
```

Run on 2026-12-09 on the stack, its agent restarted on this build, the two apps left running from the agent before it
(their containers and networks outlive it). Both answered through the router, on ports 26110 and 28702. From inside
isob, isoa's port on `127.0.0.1` was refused at once, and on the server's own address timed out; the router
(`127.0.0.1:8080`) and the control plane (`127.0.0.1:4700`) were refused; its own port answered 200, and
`https://registry.npmjs.org/-/ping` 200 through the sandbox's proxy. `weft run isob` was refused on both apps' ports,
its own production's too, the router and the control plane, reached the registry (200), resolved its name, and showed
`nameserver 169.254.1.1` as its resolver. `isodeps` built and went ready, `pnpm install` in its container starting
from what production's last build kept (nothing to download). The 24.04 VM, where the agent is not root and the
runtime service runs the apps, first failed: every app's start read as "another program listens on port ...", three
ports, then the job failed, since the service never said whether an app listened inside its network and the agent's
own check met pasta's forward. With the service asked, the same run passed: the app answered through the router 4.0 s
after its deploy, from a container held to its limits, froze after a quiet minute and woke 3.2 s after a visitor
asked. Inside a network pasta made there, a DNS query to `169.254.1.1` got the 12 answers the server's own resolver
(systemd-resolved's, on `127.0.0.53`) gives, though 24.04's pasta says "Couldn't get any nameserver address".

Run again on 2026-12-09 with the stack's router restarted on `23f0801`, which opens new connections to an app no
faster than it takes them: isoa and isob answered through it, and from inside isob, isoa's port, the router and the
control plane were refused at once while its own port answered 200. isoa set to `--freeze-production 1` was frozen
(`weft deployments list isoa` said so), and fifty visitors asking at once woke it: all fifty answered 200 by the app,
p50 0.32 s, p95 0.36 s, the slowest 0.37 s. isoa was put back to `default` afterwards.

## Last run

- Date: 2026-12-10
- Flow: A private project (decision 0167): acme/site and acme/shop deployed, `weft networks create shop`, `weft networks add shop site shop`, then `weft access private shop on`; the router answered shop and its preview "No app is deployed at ..." (404), as a name it does not serve, the name server `ENOTFOUND` for both, and site resolved and served as before; the agent's `routes.json` held shop's two names under `private`, and under `calls` the team's two projects, the network, and both production apps on srv_a at their names; shop's container, made before it went private, ran on unchanged; `off` served shop again within 2 s (its preview 401) and its name resolved within 1 s
- Result: Pass
