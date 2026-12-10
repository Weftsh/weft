# 0076: An app's port is closed to everyone but its server

Date: 2026-12-05. Status: accepted.

## Question

Every app reaches the world through its server's router: the router holds previews to their sign-in (decision
0014), each project to its firewall and rate limits (decision 0056), and signs who opened the app (decision 0059).
But an app's container shares the server's network (decision 0047), and most apps listen on every address the
server has: Node's `listen(port)` does, and so does Next.js's `next start`. Found by hand on 5 December 2026, with the
Next.js app of flow 62: a request to the server's own address (not loopback) on the app's port, rather than to the
router, was answered by the app itself, so nothing the router does was asked of it, a preview's sign-in included.
Anyone who guesses the port reaches the app around the router. How is an app kept to its router?

## Decision

- **Apps get ports from Weft's own range**, 20000 to 29999 (`APP_PORTS` in the domain), chosen at random as before,
  and never from the kernel's ephemeral range on a server that moved it there.
- **The install closes that range to everyone but the server itself**: an nftables table of Weft's own,
  `inet weft`, whose one chain drops TCP packets for those ports unless they are sent to a loopback address
  (`127.0.0.0/8`, `::1`). Replies to the server's own outgoing connections come first and pass, so a server whose
  kernel hands out these ports for its own connections still gets its answers; a connection from outside never
  gets that far, because its first packet is dropped. The rules are the domain's (`firewall_rules`), written to
  `/etc/weft/firewall.nft` and loaded by `weft-firewall.service`: a oneshot unit that runs before the network comes
  up at every boot, after any ruleset that starts by flushing everything (`nftables.service`). The agent requires
  it: no agent starts, so no app does, on a server whose apps' ports are open. Loading the file is one change in
  nftables (the table is declared, emptied and written again), so a reinstall never leaves the ports open between
  two sets of rules. Stopping the unit leaves the rules in place; `weft-uninstall` takes them off once the apps are
  gone. Every other table on the server is left as it is.
- **The rule is by destination, not by interface.** A packet from the server to its own public address arrives on
  the loopback interface, so a rule that let in what comes on `lo` would let in any process on the server that
  asks the public address, and would be wrong in a test run from the server itself. The router asks `127.0.0.1`,
  and the agent's checks do too.

## Why

- It closes the hole without asking anything of an app. Telling every app to listen on `127.0.0.1` alone would
  leave every app that does not (most) open. A network namespace per app would close it too, but it needs a
  forwarder from the server's loopback into each namespace, which is the work of the Dockerfile apps (#104).
- nftables is in every distribution Weft installs on, and a table of its own leaves a server's other rules (a
  provider's firewall, ufw, Docker's) alone. Dropping in our own chain is enough: a packet any base chain drops is
  dropped.
- No release had shipped with the earlier range (10000 up, outside the ephemeral range), so no server has an app on
  a port outside the new one: the first release closes them from the start. A later change to the range moves
  running apps first.

## How it is proved

- The domain holds the rules (`app_ports` tests) and the install writes them as they are, loaded before the agent
  starts (`install_tests.rs`).
- `weft-adapter-runc`'s `an_app_on_the_servers_own_network_is_closed_by_the_rules` (`firewall_tests.rs`) tries the
  attack, with `an_app_in_a_container_is_reached_on_the_servers_loopback_alone` beside it: an app in a
  real container listens on every address; asked at the machine's own address it answers, until the rules load
  into a table of the test's own; then it does not, while `127.0.0.1` still gets an answer. It runs as root with
  the other container tests, locally and in CI.
- By hand (flow 63 in `docs/e2e.md`): the install script under the systemd stand-in, then the attack on a real app.
