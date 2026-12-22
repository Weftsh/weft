# 0115: The router hands its sockets to the next release

Date: 2026-12-07. Status: accepted.

## Question

An agent that takes a release (decision 0069) moves the router's binary with its own, but the running router kept the
version it started with until the server next booted or was installed again: restarting it would refuse whoever
connected between the old router going and the new one binding the ports, and cut what it was serving. So a fix to
the router never reached a server that stayed up, and the PRD's "Upgrading from N-1 to N keeps every app serving"
could not hold for the router. How does a router move to a new release with nobody refused and nothing cut?

## Decision

- **The router follows the release itself.** A router started from a releases folder
  (`<releases>/<version>/weft-router`, as systemd starts `<releases>/current/weft-router`) looks every two seconds at
  where `current` leads. When it leads to another release's router, it hands over to it
  (`bins/router/src/handover.rs`); one not started from a releases folder (a developer's, the e2e stack's) never does.
- **The old router starts the new one and hands it the listening sockets**: it listens on a Unix socket in its data
  folder (`router-handover.sock`, the `weft` user's alone), starts the new binary with the socket's path in
  `WEFT_ROUTER_TAKE_OVER`, and, once the process that connects is that very child (its pid, by `SO_PEERCRED`), sends
  it the HTTP and HTTPS listening sockets over it (`SCM_RIGHTS`, through rustix's safe calls: the workspace forbids
  `unsafe`). They are the same sockets, with the same queue: nothing is bound again.
- **The new router serves before the old one stops.** It says hello to the agent (decision 0017: from then on its
  boot fences freezes and wakes), starts taking connections from the sockets it was handed, tells systemd it is the
  service's main process now (`MAINPID=`, which the unit's `NotifyAccess=all` lets it say), and only then tells the old
  router it serves. For that moment both take connections from the one queue.
- **Then the old router stops, as on SIGTERM** (decision 0054): it takes no new connection, answers what it took (up
  to five seconds), keeps every minute it counted and writes its last load report, tells the new router it is done,
  and exits. A connection it took a moment before stopping, whose request is still on its way, is given half the drain
  for it before being closed: hyper closes a connection that has not yet been asked anything at once when told to
  stop, which turned away one visitor in about 20,000 in the handover test (`bins/router/tests/handover.rs`). Both
  listeners serve through the same loop for that (`bins/router/src/serving.rs`), and a SIGTERM drains the same way.
  The new router starts writing its own reports, freezing idle apps, asking for certificates and following
  `current` itself only once it hears that (or the old one has gone), carrying its counts on from the old one's last report: never two
  routers writing the agent's report at once, and every request counted once.
- **A new router that cannot serve changes nothing.** One that exits, or does not say it serves within three minutes
  (it waits up to 150 seconds for the agent to answer its hello), is stopped, and the old one carries on and tries
  again a minute later. The hello waits that long because `current` often moves as the agent restarts beside it (an
  install, decision 0175), and a restarting agent first finishes the job under way, which systemd allows 90 seconds,
  then starts: waiting 20 seconds, as it first did, a router on a slow server gave up, and the move came a minute late. Under a unit installed before this release, which lacks `NotifyAccess=all`, the router does not try:
  systemd would refuse the new main process and restart the service. It says so, once; installing again fixes it.
- `specs/tla/RouterHandover.tla` checks it: visitors connecting at any moment, the new router free to die before it
  serves. Nobody is refused, one router reports at a time, every answered request is counted once, and every visitor
  is answered. A restart (the old router gone before the new one binds), an old router that stops as soon as it has
  handed the sockets over, and a new router that reports as soon as it serves each break it. The handover test runs
  the real binary from a releases folder under four visitors' steady requests, moves `current` to the next release,
  and holds that not one request went unanswered, that the old router exits, and that a release whose router cannot
  serve leaves the router serving on.

## Consequences

- A release reaches the router within seconds of the agent taking it, on every server, with no reboot.
- A router release that serves and then dies is restarted by systemd at the release it died on, as any crash is:
  the kill switch is what sends it back. Neither the agent's trial nor the rollout's own health (decision 0069) watches
  the router: both know the agent alone (as changed 21 December 2026, below).
- For a moment the old router's wakes are refused by the agent (the new router's hello fences them): a request held
  on a wake in that moment gets the retryable answer a wake that fails gives.
- A stream longer than the old router's five seconds of draining is cut, as on any restart.
- Servers installed before this release keep their router until it is next restarted, as before, and take the
  handover from their next install on.

## Changed 21 December 2026: a router that stays behind is named

A router that could not hand over served on by the release before, and only its own log said so: the server read as
healthy on the new release, in the rollout and in the list of servers, with whatever that release fixes in the router
not fixed there.

- The router writes its release into its load report, the agent passes it on with every call (`router_version`), and the
  control plane keeps it on the server's record. `weft servers list` says `router on 0.1.8` under a server whose router
  runs another release than its agent, and `weft agents rollout` names each such server and what to do there.
- The rollout names one only once ten minutes have passed since the server was told to take the release, as long as it is
  given to call in on it: the router moves after the agent, and may wait three minutes for it.
- It does not halt the rollout. A halt sends every server back, and one server's router held up by a long job, or by
  whoever runs that server, is no reason to.
- A server whose agent or router is from before this says nothing of its router, and is not named.
