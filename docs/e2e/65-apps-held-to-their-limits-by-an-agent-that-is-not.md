# 65. Apps held to their limits by an agent that is not root

The stack of flow 64 (an in-memory control plane on :4790, srv_dk's agent and router on :8090, acme/box from its
Dockerfile), with the agent run as `wefttry`, an ordinary user as an installed agent's `weft` is, then as root.

```sh
weft projects create box --repo acme/box && weft env set box GREETING "hello from a build variable"
weft deploy box
curl -H "Host: box.weft.localhost" http://127.0.0.1:8090/hello  # weft-bare-host: own control plane (#1554)
```

This sandbox's cgroups are v1 and its first process is not systemd, so no cgroup can be handed to a user here. As
`wefttry`, the agent said why, and ran its apps and builds in containers all the same:

```
 WARN apps run in containers, isolated but held to no limits: the agent is not root engine="runc" error="the server's cgroups are not cgroup v2, where a cgroup can be handed to a user"
 WARN builds run in containers, isolated but held to no limits: the agent is not root engine="runc" error="the server's cgroups are not cgroup v2, where a cgroup can be handed to a user"
 INFO Dockerfiles are built with buildah
```

The deploy was ready, and box answered through the router, 200: "built with GREETING=hello from a build variable;
uid 0; PORT=3000; os Alpine Linux v3.25; agent token not seen". As root, the agent said "apps run in containers, each
held to its limits" and "builds run in containers, each command held to its limits".

The cgroup systemd hands an installed agent (cgroup v2, systemd 254 or later, the unit's `Delegate=cpu memory pids` and
`DelegateSubgroup=agent`) is checked by the runc adapter's `delegation::on_systemd::` tests, which run as root on CI's
runner (Ubuntu 26.04) and nowhere `cargo xtask` cannot find one: a unit made as the install makes the agent's runs runc
as `nobody` with the `config.json` the adapter writes for an agent that is not root and was handed that unit's cgroup;
the container's `memory.max`, `pids.max` and `cpu.max` must hold its limits, a `runc update` as `nobody` must raise
them, and a restart of the unit must leave the container running, with the new main process in the agent's subgroup,
and held to its raised limits again once the limits the runtime kept are set, as the next agent sets them: CI found
that systemd's restart leaves them at `max` (decision 0078).

By hand, with the agent as root: box's production container was held to 512 MB (`memory.limit_in_bytes` 536870912,
and `512 1000 1024` kept in its `.limits` file). Its limit was set to 300 MB behind the agent's back and the agent was
stopped and started again; the app's one process ran on, the new agent set 536870912 again, and box answered 200.
Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: Apps held to their limits by an agent that is not root: as `wefttry` on this sandbox's cgroup v1, the agent saying why its apps and builds hold no limits and still serving acme/box from its container (200); as root, each held to its limits; the cgroup systemd hands an installed agent checked by the runc adapter's tests on CI
- Result: Pass (decision 0078)
