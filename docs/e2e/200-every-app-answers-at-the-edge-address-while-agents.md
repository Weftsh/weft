# 200. Every app answers at the edge address while agents are cut off

The team's edge address with three servers, an app on each, while the agents of two of them cannot reach the control plane,
and while two of them are gone (decision 0086, and flow 74 for the rest of edge mode). `tools/e2e/edge.sh` starts from
nothing, on `up.sh`'s stack without srv_a (`WEFT_E2E_SRV_A=0`):

```sh
cargo build -p weft-control-plane -p weft-agent -p weft-router -p weft-cli
sudo env "PATH=$PATH" tools/e2e/edge.sh cut    # steps 1 to 4, about fourteen minutes
sudo env "PATH=$PATH" tools/e2e/edge.sh stop   # steps 1 and 5, about four
```

It needs root, `ip` (iproute2) and Postgres, prints each command and what came back, says `ok` or `WRONG` of each thing that
must hold, and exits 1 if one did not. Two may run at once, also beside a stack of `up.sh`: each makes itself a view of the
machine, with networks, processes and a `/tmp` of its own. `KEEP=1` runs it on the machine itself instead, wipes `$WEFT_E2E`
first and leaves it all up; `tools/e2e/edge.sh down` stops it.

- **The servers** are made with `weft servers create hetzner` in the stand-in, and each boots by the user data it was made
  with: its id, its install key and the unit's program that adds the edge address (`/usr/local/lib/weft/edge-addresses`,
  put in the run's own view). Each is this build's agent and router in a network namespace of its
  own, with its own interface and address, 95.217.0.1 to 95.217.0.3, the router on 80 and 443. The addresses look public
  because Weft asks no router at one that is not (decision 0177); nothing sent to 95.217.0.0/24 leaves the machine
  meanwhile. `WEFT_E2E_CLOUD_NET=95.217.0` has the stand-in give them.
- **The edge address** is on every server's interface, and this machine routes it to one: with
  `WEFT_E2E_CLOUD_ROUTES=<file>` the stand-in sets that route as it is asked to assign the address, so a request goes where
  the stand-in says, and writes to the file when it did (`$WEFT_E2E/routes`).
- **Certificates** are each router's own, from the ACME stand-in (`WEFT_E2E_ACME=1`), which with
  `WEFT_E2E_ACME_ROUTER=dns:80` asks for the proof where Weft's name server says the name is, as Let's Encrypt does. With a
  test authority's root (`WEFT_ACME_ROOT`) a router does not look a name up before it asks, so that check is not walked here.
- **Cutting an agent off** stops the relay (`tools/e2e/relay.mjs`) its server reaches the control plane through. **Stopping a
  server** kills its agent, its router and its apps.
- **The visitor** is 95.217.0.251, and asks each app over HTTPS once a second all the while (`tools/e2e/ask.py`). At the end
  `tools/lib/edge_requests.py` prints how each app was answered in each step. One request outside step 5 that did not get
  the app's own page is a `WRONG`, and so is a step in which an app was not asked at all. Step 5 stops two servers, so there
  the walk holds when each app must be back instead.
- **A connection that is open as the address moves** is reset: its next packet comes to a server that does not know it, which
  no router can prevent. Such a request is no `WRONG`, and the table counts it: "1 refused (1 cut as the address moved)". It
  must have been asked before the route changed, not have been over by then, and have read "Connection reset by peer". A
  reset at any other moment is a `WRONG`, and so is anything else that a request was told as the address moved.

What each step shows, and what came back:

| Step | What came back | How long an app was not answered, and why |
| --- | --- | --- |
| 1. Edge mode on, all three agents calling | "every app answers at 95.217.0.54", held by server 2, server 1 standing by. All three servers have the address on their interface and have said that they pass for it; each has its own app's certificate and the previews' wildcard, and no other app's | Never: 21 of 21 requests for each app |
| 2. The agents of the holder and the standby cut off for four minutes, their routers running | The stand-in had the address at the holder, and the names pointed at it, at each look a second apart | Never: 240 of 240 |
| 3. They stay cut off | The third server took the address 5 minutes and 26 seconds after they were cut off: "agent has not called for 5 minutes". Its own agent was cut off at once. All three apps answered from the first request, and the address stayed for six minutes more in which no agent called | Never: 445 of 445 |
| 4. All three agents back | All online within two seconds. The address stayed at the third server for the two minutes looked at; another server stood by | Never: 122 of 122 |
| 5. From the start again: the holder and the standby stop | 35 seconds later failover started their apps on the third server, and 85 seconds after the stop that took the address: "went offline and its router was not reached" | The third's own app: 85 s, until the address had moved. The other two: 92 and 93 s. The last seven or eight are their certificates: an authority asks where the address leads, so none can be had before it has moved. The routing table says that it has some two seconds after (#480), and the router then asks again at its next look (#477) |

In step 3 each app's own preview was asked too, without signing in, and must say 401. Once the agents are back,
`weft logs <app>` must have it for all three, two of them passed on by the third server: "refused a request with no session
or token from 95.217.0.251", the visitor's own address.

Both must end with "everything held".

Last run 25 December 2026: see below.

## Last run

- Date: 2026-12-25
- Flow: Every app answers at the edge address while agents are cut off (decision 0086): `tools/e2e/edge.sh`, this build's control plane on Postgres, three servers in the Hetzner stand-in, each a real agent and router in a network of its own, one app on each, asked over HTTPS every second. The holder's and the standby's agents cut off for four minutes: nothing moved. For longer than five: the third server took the address and, its own agent cut off at once, passed on for the other two. All agents back: nothing moved. 828 of 828 requests for each app answered, and the access logs name the visitor. The holder and the standby stopped altogether, run twice: the third took the address after 85 s and its own app answered at once; the other two, started there after 35 s, answered over HTTPS 7 to 8 s after the move. Both `cut` and `stop` ended with "everything held"
- Result: Pass
