# 171. A failed server's activity says why its router was not reached

A server whose agent has gone quiet is judged failed only if its router does not answer from outside, and an address
Weft does not ask (a private one, other than the one `WEFT_UPTIME_VIA` names) is never asked: the activity says which
it was, in the probe's own words, never that a router did not answer when nothing asked it (decision 0177). Set up as
for 169:

```sh
$W deploy shop --branch main   # placed on srv_one (127.0.0.1), the only server
# start srv_two (127.0.0.2), then stop srv_one's whole machine as in 167:
$W activity   # started shop's production again on srv_two: srv_one stopped answering
              #   (… its router was not reached: 127.0.0.1 is a private or local address)
              # srv_one went offline and its router was not reached: any apps it ran were started again …
# stop srv_two's whole machine too:
$W activity   # srv_two went offline and its router was not reached: its apps stay on it until it is back, …
              #   its agent has not called for 1 minute; could not connect: Connection refused (os error 111)
```

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: A failed server's activity says why its router was not reached (decision 0177): set up as for 169 (Postgres, the control plane with `WEFT_UPTIME_VIA=http://127.0.0.2:80`, srv_one's agent and router at 127.0.0.1 with 2048 MB). shop deployed onto srv_one answered "hello from shop"; then srv_two (127.0.0.2, 4096 MB) started, and srv_one's whole machine stopped at once. About a minute later the activity read "started shop's production again on srv_two: srv_one stopped answering" ("its agent has not called for 35 s and its router was not reached: 127.0.0.1 is a private or local address"), shop answered "hello from shop" at 127.0.0.2, and 44 s later "srv_one went offline and its router was not reached: any apps it ran were started again on the team's other servers" ("its agent has not called for 1 minute; 127.0.0.1 is a private or local address"): its router, at an address `WEFT_UPTIME_VIA` does not name, was never asked, where before this the entries said it did not answer. Then srv_two's machine stopped too, with nowhere left to go: "srv_two went offline and its router was not reached: its apps stay on it until it is back, or until another of the team's servers takes them" ("its agent has not called for 1 minute; could not connect: Connection refused (os error 111)"), the probe's own words
- Result: Pass
