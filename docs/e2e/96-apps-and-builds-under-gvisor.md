# 96. Apps and builds under gVisor

With `up.sh`'s stack running `front`, `shop` and `site` in runc, all three in one private network (flow 144), and
gVisor's own `runsc` release on the agent's `PATH` (Ubuntu 26.04's package crashes, decision 0107):

```sh
pid=$(pgrep -x weft-agent); kill -TERM $pid    # wait for its state to reach Z
# the agent's own environment, with WEFT_RUNTIME=gvisor added, started again
r front.weft.localhost / ; r site.weft.localhost /                      # 200, 200
runsc --root /tmp/weft-e2e/data-a/gvisor/state list                     # shop's and front's productions running
runsc --root /tmp/weft-e2e/data-a/gvisor/state exec <shop> node -e '...'   # what it reaches: below
$W deploy shop && ready shop                                            # built under gVisor
```

Its first lines said "apps run in containers, each held to its limits" with `engine="gVisor (runsc)"`, "frozen apps are
stopped, and started afresh when woken" with `error="gVisor cannot checkpoint an app on a network it was handed, as
each app's own network is"`, and "builds run in containers, each command held to its limits", under gVisor too: on runsc 20261207.2 its
default platform, systrap, ran here. It took the runc apps over (`runc list` was empty afterwards). Inside `shop`'s
container the kernel was gVisor's 4.19.0 and the uid 65534; its own port answered, and `front`'s port, the router
(8080), the control plane (4700) and Postgres (55432) were refused; `/etc/hosts` named `front.internal`,
`shop.internal` and `site.internal`, and `front.internal` and `site.internal` answered 200 from `shop`, as
`shop.internal` and `site.internal` did from `front`. The deploy ran `npm install` under gVisor (834 ms), the new
revision ran and the old one was gone, `runsc list` on `gvisor-builds` was empty, and `front` reached the new `shop`.

An agent that is not root, on a control plane in memory (:4790), as a user of its own with its router (:8090):

```sh
useradd -m wefttry       # the agent, its router and the data in /tmp/wg are its; the binaries are copied where it reads them
setpriv --reuid wefttry --regid wefttry --init-groups env WEFT_DATA_DIR=/tmp/wg WEFT_RUNTIME=gvisor ... weft-agent
$W projects create shop --repo acme/shop && $W projects create front --repo acme/front
$W networks create shopnet && $W networks add shopnet shop front
$W deploy shop && $W deploy front
curl -H 'Host: shop.weft.localhost' 127.0.0.1:8090/ ; curl -H 'Host: front.weft.localhost' 127.0.0.1:8090/  # weft-bare-host: own control plane on :4790 (#1554); 200, 200
setpriv --reuid wefttry ... runsc --root /tmp/wg/gvisor/state exec <app> node -e '...'   # what it reaches
```

It said "apps run in containers, isolated but held to no limits: the agent is not root" with `engine="gVisor (runsc)"`
and `error="the server's cgroups are not cgroup v2, where a cgroup can be handed to a user"`. Inside each app its own port answered,
and the other app's port, the control plane, the router, the git stand-in (4701) and Postgres were refused;
`shop.internal` and `front.internal` answered 200 from both. The app ran as uid 0 of its namespace with no
capabilities and `/etc` read-only, and a file it wrote in its build was `wefttry`'s on the server; pasta and runsc
ran as `wefttry`. Last run 10 December 2026.

## Last run

- Date: 2026-12-10
- Flow: Apps and builds under gVisor (decision 0107), each in a network of its own: as root on `up.sh`'s stack, the agent restarted with `WEFT_RUNTIME=gvisor` (runsc 20261207.2, systrap) took the runc apps over and served `front` and `site` (200); inside `shop`, gVisor's kernel (4.19.0), uid 65534, its own port reached and `front`'s, the router's, the control plane's and Postgres's refused, `front.internal` and `site.internal` 200 (and `shop.internal` from `front`); `weft deploy shop` built under gVisor and ran, no build container left. As an agent not root (`wefttry`, held to no limits on cgroup v1, as it said): `shop` and `front` in one network, each 200 through its router, each reaching only its own port and the other by name, uid 0 with no capabilities, its files `wefttry`'s on the server
- Result: Pass (decision 0107)
