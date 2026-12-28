# 175. The edge passes a spread production to each of its servers in turn

Under edge mode, a production spread across servers takes the edge's visitors on each of them in turn, and a spread
that starts or leaves takes none (decisions 0086 and 0178). The stack as for 174, a cloud connected to the Hetzner
stand-in, and the two servers Weft makes there, started with `tools/e2e/server.sh` on loopback addresses of their own:

```sh
WEFT_E2E_HTTPS=1 WEFT_CPUS=1 tools/e2e/up.sh       # srv_a at 127.0.0.1
source tools/e2e/env.sh
HCLOUD_TOKEN=e2e-hetzner $W clouds connect hetzner --region fsn1 --max-servers 2
$W servers create hetzner && $W servers create hetzner
export WEFT_E2E_HTTPS=1 WEFT_CPUS=1
WEFT_MEMORY_MB=4096 tools/e2e/server.sh start 1    # at 127.0.1.1; its number is the one `servers create` said
WEFT_MEMORY_MB=3072 tools/e2e/server.sh start 2    # at 127.0.1.2
# on one machine, each reaches the other from its own address only with these (`ip route del` them afterwards):
ip route add local 127.0.1.1 dev lo table local src 127.0.1.2
ip route add local 127.0.1.2 dev lo table local src 127.0.1.1
$W edge enable --cloud hetzner                     # held by the larger server, the other standing by
$W projects create hot --repo acme/busy && $W deploy hot        # placed on the larger server
H=$(host hot.weft.localhost)   # the address its certificate is for
# a certificate for $H from the stack's authority in data-1/certs and data-2/certs, and both servers
# started again as above
curl --resolve $H:8443:127.0.1.1 https://$H:8443/burn
$W activity          # within about four minutes: spreading hot's production to the other server
# connections through either edge server, one after another: answered by each server serving hot in turn
curl --resolve $H:8443:127.0.1.1 https://$H:8443/calm
$W activity          # about four minutes on: hot's production leaves the other server
# connections through either: all answered by the home, and ten minutes on the spread is gone
```

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: The edge passes a spread production to each of its servers in turn (decisions 0086 and 0178): the e2e stack on Postgres with this build's control plane, srv_a at 127.0.0.1 (2048 MB, 1 processor), a cloud connected to the Hetzner stand-in (`--max-servers 2`) and the two servers Weft made there run by hand as real agents and routers (plain processes, 1 processor each): srv_4ereh9m83swf65p3 at 127.0.0.4 (4096 MB), given the address of a server the autoscaler had removed while it sat idle, and srv_znq2tncc0wqvr2mj at 127.0.0.3 (3072 MB). `weft edge enable --cloud hetzner` gave 95.217.0.55 to srv_4ereh, srv_znq standing by. hot, a Node app from acme/busy, was placed on srv_4ereh; certificates for hot.weft.localhost came from the stack's authority. Its burn began at 10:54:50; at 10:58:49 the activity said "autoscaler: spreading hot's production from srv_4ereh9m83swf65p3 to srv_znq2tncc0wqvr2mj", serving by 10:59:41. Every connection one edge server passed to the other was then closed: "closed a connection ... passed on: its PROXY header is forged". srv_znq's routing table listed the removed server, with its key, ahead of srv_4ereh at 127.0.0.4, so it checked srv_4ereh's headers against a key nobody held, and signed its own for that key, which srv_4ereh refused. Fixed (be171c9): a routing table names one router per address, never a removed server, and of two at one address the one heard from last; with that control plane, connections through either edge server were answered by srv_znq's process and srv_4ereh's in turn. The cloud held at its limit, the autoscaler spread hot to srv_a too (srv_4ereh's pass then read `to 127.0.0.1, also [127.0.0.3], here`); srv_a's turns were closed, because on one machine srv_4ereh reaches 127.0.0.1 from 127.0.0.1, which is no edge server's address, so srv_a does not believe the PROXY header: a limit of the loopback setup, as servers have addresses of their own. The calm began at 11:08:53; at 11:12:31 "autoscaler: hot's production leaves srv_a" ("used no more than 30% of their processors in each of the last 3 minutes, and its requests are not rising"), both edge servers' passes dropped 127.0.0.1 (srv_znq `to 127.0.0.4, here`, srv_4ereh `to 127.0.0.3, here`), and four connections through each, at 11:13:22 and again at 11:16:54, alternated between the two processes, all answered. At 11:17:31 "hot's production leaves srv_znq2tncc0wqvr2mj": neither table passed hot, and connections through srv_znq were answered by its own leaving process, where no name or router sends to a leaving spread. Fixed in this change: an edge server whose spread starts or leaves passes every connection on to the servers serving it. With that control plane (11:20:58), srv_znq's table passed hot.weft.localhost and main--hot.preview.weft.localhost to 127.0.0.4 alone, and eight connections through either edge server were all answered by srv_4ereh's process. At 11:28:11 srv_znq's spread was gone: `weft servers list` named nothing under it, its table no route of hot's and the pass to 127.0.0.4 alone, its process had stopped, and eight more connections through either edge server were all answered by srv_4ereh's process.
- Result: Pass, after two fixes: a removed server's key in the routing table (be171c9), and an edge server answering for its own starting or leaving spread
