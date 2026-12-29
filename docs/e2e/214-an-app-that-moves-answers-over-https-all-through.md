# 214. An app that moves answers over HTTPS all through

Apps move between three servers while each is asked over HTTPS at the team's edge address, twice a second (decisions 0071
and 0086, `specs/tla/MovedCertificates.tla`). It is flow 199 with an edge address, and with certificates that the routers
get themselves, from an ACME authority on this machine, as an app arrives. Flow 199 had neither, so it did not see that
visitors were refused (#597). `tools/e2e/edge.sh` starts from nothing, on the servers, the authority and the edge address
that flow 200 describes:

```sh
cargo build -p weft-control-plane -p weft-agent -p weft-router -p weft-cli
sudo env "PATH=$PATH" tools/e2e/edge.sh moves     # steps 0 to 4, about an hour
sudo env "PATH=$PATH" tools/e2e/edge.sh moves 1   # steps 0 and 1 alone, about a quarter of one
```

It prints each command and what came back, each phase of each move, `ok` or `WRONG` of each thing that must hold, and at the
end the table below, by name; it exits 1 if one thing did not hold. Two may run at once, or one beside flow 200's.

- **The apps:** site, shop and front on server 1, back (front's repository again) on server 2, none on server 3, which is the
  emptiest and so gets the edge address.
- **The custom domain** is `www.shop.example.com`, a CNAME to shop's own name, made at the stand-in for its owner's DNS.
  `tools/e2e/acme.mjs` follows it from there to the edge address, as Let's Encrypt would.
- **The visitors** ask each of the five names every half second, each request on a connection of its own, at the edge address,
  which this machine routes to the server that the Hetzner stand-in says has it. **Refused** is a request that no answer came
  to: the connection was refused, or its TLS, or nothing came in 30 seconds. An answer that is not the app's own page is not
  counted there, and is a `WRONG` too.
- **No certificate is put in place.** Before each move the walk looks that the new server has none for the app.
- **A move is over** when the server it left forwards no more, ten minutes after visitors are led to the new one. Each step
  waits for that.
- **The authority out of reach** is the relay from the servers to it that is stopped. The stand-in itself runs on, as it keeps
  the routers' accounts in memory.

What each step shows, and what came back, over all five names. `edge.sh` says it of each name too:

| Step | What came back | Connections | Refused | The slowest request |
| --- | --- | --- | --- | --- |
| 0. Edge mode on | Server 3 holds the address, server 2 stands by | 437 | 0 | 14 ms |
| 1. The autoscaler, turned on, moves an app onto the holder to even servers out | front went from server 1 to 3, and ran there 10 s after its move was booked. Visitors were led to it after 36 s | 6,824 | 0 | 10.0 s |
| 2. A person drains the holder | front went to server 2, the third one, and the address too | 6,601 | 0 | 10.2 s |
| 3. Server 1 is drained, while server 2 has the address | shop, with its custom domain, and then site went to server 3 | 6,904 | 0 | 10.3 s |
| 4. The authority cannot be reached, server 3 is drained, and ten minutes later it can | shop and site ran on server 2, the holder, within 40 s, and it had no certificate for either. Visitors were led to the old server until 14 minutes after the authority was back, when server 2 asked it again and had them | 20,710 | 0 | 10.2 s |
| Step 1 on 00b34f8e, the commit before #606 | shop went from server 1 to 3. For its two names every connection was refused from when its move was booked until 14 s later, 26 and 27 of them: "tlsv1 alert access denied" | 6,529 | **53** | 18 ms |

The slowest requests are those held while the app stops on one server and starts on the other. Which app goes in step 1 is
Weft's choice: the one asked least in the minutes before. In step 4 a router that got no answer from the authority waits
before it asks again, longer each time, so the certificates came later than the authority did.

Draining the holder in step 2 moves the edge address too. A connection that is open at that very moment is reset, as its
next packet comes to a server that does not know it: one request then reads "Connection reset by peer". The walk knows
when the address moved, counts that request in its table as "cut as the address moved", and does not say `WRONG` of it (flow
200 says which requests those are). The run below had none. A reset at any other moment has another cause, and is a `WRONG`.

To run step 1 on an older commit, build its four programs and put them in a folder of their own in `target/`. It must end
with `WRONG` for that app's names:

```sh
git worktree add target/src-before-606 00b34f8e
(cd target/src-before-606 && CARGO_TARGET_DIR=../before-606-build cargo build -p weft-control-plane -p weft-agent -p weft-router -p weft-cli)
mkdir -p target/before-606 && cp target/before-606-build/debug/weft{,-control-plane,-agent,-router} target/before-606/
sudo env "PATH=$PATH" WEFT_E2E_PROFILE=before-606 tools/e2e/edge.sh moves 1
```

## Last run

- Date: 2026-12-25
- Flow: An app that moves answers over HTTPS all through (decisions 0071 and 0086): `tools/e2e/edge.sh moves`, main at dd75502b on Postgres, three servers in the Hetzner stand-in, each a real agent and router in a network of its own, edge mode on, certificates from the ACME stand-in, four apps and a custom domain asked twice a second. Six moves, onto the holder, off it, between the other two, and two onto the holder while the authority could not be reached for ten minutes: 41,476 connections, none refused, and every one answered with the app's own page. `moves 1` on 00b34f8e, before #606: 53 of 6,529 refused in the first step
- Result: Pass
