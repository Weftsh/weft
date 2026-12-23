# 0166: Every app has a network of its own

Date: 2026-12-09. Status: accepted.

## Question

Decision 0076 closed an app's port to everyone but its server, by destination: a packet for Weft's ports is dropped
unless it is sent to a loopback address. The router asks `127.0.0.1`, and so does everything else on the server, and
an app's container shared the server's network (decision 0047). So any process an app started could open `127.0.0.1`
on another app's port and reach it around the router: a preview reaching production past its firewall and rate limits,
a protected preview or an internal tool reached without signing in. Everything else the server keeps on its loopback
was in an app's reach too: the router's own ports, and on a self-hosted server the control plane's API and its
Postgres. Teams never share a server (decision 0041), but a team's apps are not all equally trusted: a preview runs a
branch's code and every dependency it pulls in. Found on 9 December 2026, when the maintainer asked whether one app can
be kept from another, as a backend reached only by its frontend is on platforms with private networks. How is an app
kept to the router, from inside the server as well as from outside?

## Decision

- **Every app process runs in a network of its own**, as an app built from a Dockerfile already did (decision 0077):
  web processes, their replicas and workers. pasta, run as the app's user, makes it, listens on the server's loopback
  on the app's port alone and forwards to the same port inside, so `PORT` is what it was. Inside, the app has a
  loopback of its own and still reaches itself on `127.0.0.1:$PORT`; nothing on the server's loopback is in its reach
  (`--no-map-gw`): not another app, not the router, not the agent, not whatever else the server runs.
- **The router's connection reaches the app on its own loopback**, from its loopback, as on the server's network, so
  an app that listens on `127.0.0.1` or `localhost` is reached as it always was. pasta did that by default until 2024
  (Ubuntu 24.04's does); a newer pasta (Ubuntu 26.04's, 0.0~git20260120) hands such a connection to the network's own
  address unless asked with `--host-lo-to-ns-lo`, so an app on its loopback was never reached and the router's
  connection was reset: CI's first run on 26.04 found it, in the snapshot tests, whose app listens on `127.0.0.1`. The
  agent asks for it wherever pasta takes the option, once, by how `pasta --host-lo-to-ns-lo --version` ends: Debian
  13's pasta (0.0~git20250503) knows it, but writes its `--help` unflushed before `_exit`, so the help read through a
  pipe was cut short before the option, the agent left it out, and the VM test on Debian 13 had the router's
  connections reset (heavy run 48380544509).
- **The router opens connections to an app no faster than the app takes them.** pasta takes each of the router's
  connections at once, whatever the app's queue of connections it has not yet taken holds, and only then opens its own
  to the app. Fifty visitors held while an app woke became fifty connections at once; an app with a short queue
  (Python's `http.server` keeps five) had the rest dropped, and the kernel tried each again after 1, 3 and 7 s: the
  load suite's wake storm took 7.9 s at the 95th percentile, where its target is 2 s (heavy run 48380544509). When the
  router reached the app itself, the app's queue held the router's connections back, and the requests behind them took
  the connections the first had finished with. Now the router holds itself back (`bins/router/src/opening.rs`): at
  most four connections to one app are new at once, each until the app first answers on it or 20 ms pass, and a
  request waiting for one takes whichever connection comes free first.
- **Its addresses are the network's own**, `169.254.1.2/16` and `fd77:6566:7400::2`, with pasta at `169.254.1.1` as
  its gateway and DNS server; pasta's default would copy the server's own public address in. Its outgoing connections
  leave as the server's own. Its DNS goes through pasta to the server's resolver: the container's `/etc/resolv.conf`
  names `169.254.1.1`, with the server's own `search`, `domain` and `options` lines. This also fixes an image app that
  asked for the server's public address (its own production's name, say) and was answered by itself.
- **Builds, one-off commands, command crons, the preview's screenshot and a Ruby site's build too**: each command's
  container gets a network of its own with nothing forwarded in, so a build or a branch's `weft run` reaches no app.
  What a command must reach on the server's loopback is named for it (`CommandSpec::reach`): the screenshot's Chrome
  is handed the router's port, and nothing else is.
- **A proxy on the server's loopback still works.** A server that reaches the internet through a proxy on its loopback
  (named by `HTTPS_PROXY` and the others the agent passes on) has that port, and only that port, forwarded from each
  network to the server's loopback (`pasta --tcp-ns`). Never a port in Weft's range.
- **Snapshots keep working.** A container that joined a network made for it is checkpointed with that network left
  out (CRIU's external namespaces), and pasta then ends; a restore makes a new network the same way and runc restores
  the app into it. The socket it listens on comes back. Where the agent is root, the container joins only the network,
  not pasta's user namespace, since runc cannot checkpoint a process in a user namespace it did not make. An image
  app's container, which joins both, is marked as one (`IMAGE` in its bundle) and stopped rather than snapshotted,
  as before.
- **A port another program took first** now fails the app's start (pasta cannot listen there), where before the app
  failed to listen: the agent sees the port taken either way and starts the app on another, as it already did for a
  program that took the port before the app listened (`bins/agent/src/listener.rs`), and says why the start failed.
- **Whether an app listens is asked inside its network.** pasta's forward takes a connection on the server's side as
  soon as the network is made, whether the app listens yet or not, and it is pasta that holds the port there, so the
  agent's own check (a connection, then whose socket took it) would see another program's. The runtime answers instead,
  from the network's own tables. For an agent that is not root, the root runtime service is asked over its socket
  (decision 0132); a service of an earlier release cannot read the call and runs no app in a network of its own, so the
  server's tables still say for its apps. The VM test found the gap on Ubuntu 24.04: every app the service ran was taken
  for one whose port another program held, and moved from port to port until its start failed.
- **pasta and its holder are known by pid and start time**, kept in the container's bundle, so `disconnect` ends the
  processes that were started and never another the system has since given one of their pids. An agent that starts
  ends the networks of the builds an earlier agent left mid-build, and a container's bundle is never cleared while its
  network runs. Each was a leak the runc suite showed: pasta processes left under `init` with nothing in their network.
- **An app whose pasta ended reads as exited** (amended 10 December 2026), and starts again in a network of its own.
  The holder keeps pasta's sockets, the app's port on the server among them, so once pasta had ended (a crash, a kill
  by hand) the port still took connections that nothing answered, a request through the router waited 1.7 s for a 502,
  and the app read as running for as long as its container did (the hand run of decision 0034's amendment).
- **Ubuntu 24.04**: its `passt` package (0.0~git20240220) ships an AppArmor profile for `passt` but none for `pasta`,
  and 24.04 restricts unprivileged user namespaces (`kernel.apparmor_restrict_unprivileged_userns = 1`), so pasta, run
  unconfined, could map no user ("Couldn't write to /proc/self/uid_map: Operation not permitted") and made no network.
  That stopped the installed agent's containers and the root runtime service's alike, and had already stopped an image
  app on an installed 24.04 server, which no test had run. Where the switch is on and no profile in `/etc/apparmor.d`
  attaches to `/usr/bin/pasta`, the install writes `/etc/apparmor.d/usr.bin.pasta`: the profile Ubuntu gives `runc`
  (`flags=(unconfined)`, `userns,`), marked as Weft's, and loads it. A later `passt` package that ships its own profile
  at that path replaces it as a conffile, so there is never a second profile for one program. `weft-uninstall` removes
  it only while it is still Weft's. This lets any local user make a user namespace through pasta, as Ubuntu already
  lets them through `runc`, and as 26.04's own profile for pasta does. Debian 13 does not restrict them; 26.04's
  `passt` has its profile.
- **No fallback to the server's network.** Where pasta cannot make a network, the runtime's start check fails and the
  agent says why and runs apps as plain processes (decision 0047's fallback for a server where runc cannot run), as it
  would for any other reason containers do not work there; it never runs a container on the server's network.

## What it costs

Measured here, on the `passt` 0.0~git20240220 that Ubuntu 24.04 ships: pasta holds 31.5 MB of memory per running
process (29.5 MB of it its own buffers, touched as it starts, whatever it forwards), and nothing for a frozen app,
whose network goes with it. Making a network and ending it takes 40 to 75 ms. Every connection from the router crosses
pasta, which splices loopback connections in the kernel. pasta's memory is the server's, beside the apps' limits, as
the router's and the agent's are; the PRD's targets for a wake and the router's overhead are held by the load suite
(decision 0118), which runs on this.

## Why

- pasta is already on every server (decision 0077), runs without root, and is what makes an image app's network
  already; a network per app made by the agent itself (veth pairs and NAT) would need root, a bridge and rules of its
  own beside whatever else the server's firewall holds, as Docker's do.
- A firewall that knew which app sent a packet would need each sender's cgroup in nftables (`socket cgroupv2`), which
  nftables resolves once, when the rules load, and systemd makes anew each time a unit starts; and an app could still
  reach whatever else listens on the loopback. Every app runs as the same user, so `meta skuid` cannot tell them apart.
- It is the ground a private network between a team's apps would stand on: an app reaches another only where a port is
  forwarded into its network.

## Upgrades

No server has run this release yet. An agent that moves to it takes over the apps the last one left running, on the
server's network, as they are, and gives each its network when it next starts it (a deploy, a wake, a restart): until
then those apps are as reachable as they were.

## How it is proved

- `weft-adapter-runc`'s tests try the attack, as root: an app in a real container asks `127.0.0.1` on another app's
  port, and on a port something else on the server listens on, and is refused; it still reaches its own port and the
  internet; a build command is refused the same way; a listener standing in for a proxy is reached on its port alone;
  a command handed a port reaches it and nothing else. They fail on the tree before this decision. The leak tests fail
  without the sweep.
- The snapshot tests save and restore an app with its network, on the CI runner and in the VM matrix (this sandbox's
  root lacks a capability CRIU needs).
- A test starts an app through the runtime service and asks, as the agent does, whether it listens: the network's
  forward takes a connection at once, and the service says "not yet", then "listening". Before the service answered
  the call, it said nothing, and the agent fell back to the server's tables.
- The install's tests run its AppArmor step against a stand-in `apparmor.d` laid out as 24.04's and 26.04's are, and
  the uninstall's tests take the profile off only while it is Weft's.
- The VM matrix installs over SSH on a fresh Ubuntu 24.04, 26.04 and Debian 13 and serves, freezes and wakes an app;
  on 24.04 it failed twice before passing, first as pasta could map no user, then as the agent took each app the
  runtime service ran for another program's. There, whose resolver is systemd-resolved's on its loopback, 24.04's
  pasta says it finds no nameserver, and answers at `169.254.1.1` all the same: a query asked inside a network it made
  got the answers the server's own resolver gives.
- By hand (flow 142 in `docs/e2e.md`): two apps on the e2e stack, each asking for the other, the router and the
  control plane on `127.0.0.1`, and a `weft run` of one asking for the other; a build that installs from npm through
  the sandbox's proxy.
- The router's test sends fifty requests at once through a stand-in for pasta (a forwarder that takes every
  connection and then opens its own) to an app whose queue holds five. Before, a connection waited 1.05 s to be taken;
  now none waits, and all fifty are answered in about 30 ms, in 30 runs of 30, beside six busy loops on four
  processors as well. The load suite by hand on release binaries: the wake storm's 95th percentile 184 ms in the first
  round and 968 ms in the second (a wake here is a fresh start, as CRIU cannot run), where on the commit before the
  first round's slowest answer took 2.0 s.
- IPv6 inside the network is configured but untried with a server that has IPv6 of its own: this sandbox and the CI
  runners have none.

Changed 21 December 2026: a Dockerfile's build has a network of its own as well, buildah with it, made from the same
description (`weft_domain::container_network`, decision 0220). And on a kernel without IPv6 pasta is asked for IPv4
alone: a pasta from 2025 on, given an IPv6 address there, made no network at all, and no app started.

Changed 23 December 2026: what the router promises an app with a short queue is said as far as it can be kept. While the
app answers each connection within 20 ms, no more than four are ever untaken, and its queue of five never overflows. An
app that takes none for longer (its server is too busy to give it processor time, or it answers one request at a time
and takes longer than that over one, on an idle server too) is sent four more every 20 ms, so its queue overflows, and
the requests on the dropped connections wait the second until the kernel tries again. The router's test promised that
never happens, and failed once on a busy CI runner. The router cannot promise it: behind pasta only an answer says that
a connection was taken, so an app that takes none looks the same as one that is slow to answer. Waiting longer would
only move the limit, and every app slow to answer would pay for it: at 100 ms instead of 20, the last of fifty requests
would be sent on after 1.2 s instead of 240 ms. Now one test holds that the queue never overflows while the app answers
in time, one that an app which takes nothing for longer still answers every request, and one the four and the 20 ms, on
a clock of its own. They have the two numbers written out, so changing either in the router fails them. None depends on
how fast its machine is.
