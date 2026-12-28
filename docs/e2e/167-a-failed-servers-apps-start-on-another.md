# 167. A failed server's apps start on another

Every control plane looks for failed servers every ten seconds. A server has failed when its agent has been quiet
for half a minute and its router answers nothing from outside; its apps then start on the team's other servers that
have room, and their names follow (decision 0177). A server only cut off from the control plane, its router still
answering, keeps them. Two servers on one machine show both. Run this build's control plane on Postgres with
`WEFT_DNS_LISTEN=127.0.0.1:5355` and `WEFT_DNS_PRIVATE_ADDRESSES=1`, then, for each server, an agent
(`WEFT_SERVER_ID`, a `WEFT_DATA_DIR` of its own, `WEFT_PUBLIC_ADDRESS`, `WEFT_ROUTER_URL=http://<address>:80`,
`WEFT_MEMORY_MB`) and a router (`WEFT_ROUTER_LISTEN=<address>:80`, the same data directory): srv_one at 127.0.0.1
with 2048 MB, and srv_two at 127.0.0.2 with 4096 MB, so a new app goes to srv_two. Deploy a Procfile app, and ask
every two seconds what each address answers for it and what the name server says:

```sh
source tools/e2e/env.sh
$W projects create shop --repo acme/shop && $W deploy shop
H=$(host shop.weft.localhost)
curl -s -H "Host: $H" http://127.0.0.2/   # hello from shop
dig +short @127.0.0.1 -p 5355 $H         # 127.0.0.2
kill -KILL $SRV_TWO_AGENT                                   # cut off: for a minute and more, nothing moves
# start srv_two's agent again; once it reads online, stop the whole machine:
kill -KILL $SRV_TWO_AGENT $SRV_TWO_ROUTER $(pgrep -P $SRV_TWO_AGENT pasta)
runc --root $SRV_TWO_DATA/containers/state kill <container> KILL
$W activity     # started shop's production again on srv_one: srv_two stopped answering
```

Stop the failed server's containers with it: on one machine, two servers' containers of the same app share a cgroup
by name, and a container left running keeps the other server from starting its own. Last run 11 December 2026: see
below.

## Last run

- Date: 2026-12-11
- Flow: A failed server's apps started on another (decision 0177): this build's control plane on Postgres, its name server on 127.0.0.1:5355 publishing private addresses, and two servers on one machine, each a real agent and router on an address of its own at port 80: srv_one at 127.0.0.1 (2048 MB), srv_two at 127.0.0.2 (4096 MB). shop, a Procfile app from acme/shop, was placed on srv_two, answered "hello from shop" there, and its name read 127.0.0.2. Cut off: srv_two's agent killed (SIGKILL), its router left up. For 80 s, asked every 2 s, srv_two read offline, its router answered 200 for shop, the name still read 127.0.0.2 and nothing moved. Failed: the agent started again, then agent and router killed together. 24 s later, 30 s after the agent's last call, the name read 127.0.0.1 and the activity log said "started shop's production again on srv_one: srv_two stopped answering", once. srv_one claimed shop's rebuild a second later and built it, but could not start it while srv_two's container, still running on this one machine, held the cgroup the two share by name (a machine that fails takes its containers with it); once that container was stopped, srv_one served shop within 3 s. Then srv_two came back ("back online after 3 minutes", nothing of shop on it), and srv_one's agent, router, pasta and container were stopped at once, as a machine dies: 30 s later srv_two served shop from the build it had kept, with no rebuild, the name read 127.0.0.2, and the entry said "its agent has not called for 38 s and its router did not answer". The offline entry before it still says a failed server's apps "keep serving as they were": to be changed with the words of the offline entry
- Result: Pass
