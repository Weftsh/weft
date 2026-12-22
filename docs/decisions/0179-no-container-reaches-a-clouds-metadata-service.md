# 0179: No container reaches a cloud's metadata service

Date: 2026-12-11. Status: accepted. Adds to decision 0166: each network pasta makes for a container now refuses what a
container may never reach on the link-local range.

## Question

A cloud's metadata service answers every process on a server at a link-local address, `169.254.169.254`, with no
key. On a server Weft makes, it hands out the server's first-boot script, which is the install script, and so the
server's agent key: `create_server` (`crates/application/src/clouds.rs`) passes `cloud_script_for` as the server's
user data, and `server_install.rs` writes a `wsa1.` key issued for that server into it. DigitalOcean's documentation
says a Droplet reaches its metadata, its user data among it, at that address (read 11 December 2026); Hetzner's and
Vultr's were not confirmed from their documentation. On a server someone brings to AWS, Google Cloud or Azure, the
same address hands out what the instance itself may do in its cloud: its role's credentials. AWS also answers at
`fd00:ec2::254` on an instance with IPv6, and Google Cloud at `fd20:ce::254`.

Decision 0166 gave every app process, build and one-off command a network of its own, but its outgoing connections
leave as the server's own, and the threat model listed the metadata service as unverified (section 5, item 13). Tests
written for this (`an_app_never_reaches_a_clouds_metadata_service`, `a_build_never_reaches_a_clouds_metadata_service`,
under runc and gVisor) found `169.254.169.254:80`, `169.254.170.2:80` (AWS's service for containers' credentials) and
`169.254.0.1:80` all reached from inside a container. A preview runs any branch's code and every dependency it pulls
in; with the agent key it could claim the server's builds and read the routing table, and with an instance's role
whatever that role reaches.

## Decision

- **Each container's network refuses the link-local range but its own four addresses.** As pasta's holder starts, it
  adds routes that prohibit every address in `169.254.0.0/16` but `169.254.1.0/30` (pasta at `.1`, the container at
  `.2`), as fourteen ranges each narrower than the network's own `/16`, so the network keeps its route to pasta and its
  DNS; and, where the kernel has IPv6, `fd00:ec2::254` and `fd20:ce::254`. A connection to any of them fails at once
  with `EACCES`, in the network's own kernel, whatever the container runs: runc's or gVisor's (gVisor uses the
  network's own stack, `--network=host` in it). `refusing!` in `crates/adapters/runc/src/network.rs`.
- **Routes in the network, not a rule on the server.** The holder runs as root of the namespaces pasta made, which the
  container (no capabilities) cannot take them from. A rule on the server by user would also stop the agent, which on
  an installed server is the same user pasta runs as, and pasta's own DNS forwarding to a link-local resolver (AWS's
  `169.254.169.253`). The server's own programs still reach the metadata service, pasta among them: it asks the
  server's resolver from outside the network.
- **Apps an earlier agent started are held to it as the next one takes them over** (`refuse_again`, called from
  `RuncRuntime::take_over`), entering the network through its holder, as root or as the agent's user. An agent
  upgraded with its apps running closes the hole at once, not only once each app next starts. If it cannot, the app
  runs on and the agent says so in its log.
- **No setting turns it off.** An app that needs cloud credentials gets them as variables, as on Vercel, where no app
  reaches an instance's metadata either.

## Consequences

- Apps, builds, one-off commands, command crons, the preview's screenshot and a Ruby site's build reach no metadata
  service on a server whose containers have networks of their own. Tested by the tests above and by
  `refuses_every_link_local_address_but_the_networks_own`, `refuses_a_clouds_metadata_service_to_an_app_it_takes_over`
  (runc and gVisor) and `refuses_a_clouds_metadata_service_again_as_the_agents_user` (gVisor under an agent that is not
  root). Each take-over test fails with the take-over's step taken out.
- An app on AWS that read its instance's role from the metadata service stops getting it: it is given keys as
  variables instead.
- A server that runs plain processes (`WEFT_RUNTIME=processes`, or no runc) gives its apps no network of their own, and
  they still reach the metadata service, as they reach everything else on the server (decision 0166).
- The agent key is still in a Weft-made server's user data, and anything on the server outside a container (an escape
  from one, a program its owner runs) still reads it. A key good only for the first call, swapped for the lasting one,
  would take it out of user data; not built yet.

Changed 21 December 2026: the addresses refused are one table, `weft_domain::container_network::REFUSED`, each with whose
it is and what answers there, and the script that refuses them is made from it. It holds what this decision left out:
Azure's WireServer (168.63.129.16), which is not link-local, Alibaba Cloud's metadata service (100.100.100.200), and the
IPv6 ones of Oracle Cloud, Akamai, Scaleway, Hetzner and OpenStack's clouds. They are what cloud-init 26.2 asks as a
server first boots. DNS on Azure, whose resolver is the WireServer's address, still works: pasta asks it from the
server's side. A Dockerfile's build is refused them too (decision 0220).

Changed 22 December 2026: a firewall in each network (nftables, the table `weft_refused`) drops whatever is sent to those
addresses, and the routes stay beside it. Routes alone do not hold: the kernel lets a program tie a socket to the
network's interface, with no capability, and such a socket is not held to them. The firewall sees every packet, however
its sender chose its way, and the routes still tell whoever only asks at once, where a dropped connection waits. Both are
in the script `refusing` makes, so apps, builds, one-off commands and a Dockerfile's build have them, and apps that run
already get them as the next agent takes them over. nftables is on every server Weft installs (decision 0076).
`an_app_never_reaches_a_clouds_metadata_service` and its like for builds and under gVisor ask every address both ways.
