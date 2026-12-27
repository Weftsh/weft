# 101. The router moves to the next release

The e2e stack up (`WEFT_E2E_HTTPS=1`), its router stopped and started again from a releases folder as systemd starts
it, with the stack's own settings: `releases/1.0.1` and `releases/1.0.2` each a copy of `target/debug/weft-router`,
`current` leading to 1.0.1 (decision 0115):

```sh
source tools/e2e/env.sh
WEFT_DATA_DIR=/tmp/weft-e2e/data-a WEFT_ROUTER_LISTEN=127.0.0.1:8080 WEFT_ROUTER_TLS_LISTEN=127.0.0.1:8443 ...   releases/current/weft-router &
python3 load.py 14 $(host shop.weft.localhost) $(host site.weft.localhost) $(host appsdk.weft.localhost) &   # four visitors, Connection: close
sleep 4; ln -sfn 1.0.2 releases/current.next && mv -T releases/current.next releases/current
```

The load answered 17,309 requests with 200 and refused none. The router said "the release changed: handing over to
its router" with `path=releases/1.0.2/weft-router`, then, from the new process, "weft router serving in place of the
router before it", and the old one "weft router handed over: answering what is in flight" with `pid=31580` before it
went. `ss` showed :8080 and :8443 held by 31580, running `releases/1.0.2/weft-router`. `load.json`'s minute counted 17,315 requests: the load and six
readiness and uptime checks, so the requests on either side of the handover were counted once each.

Then `current` led to 1.0.3, whose router is a script that exits 1: "the next router did not take over: this one serves
on" with `path=releases/1.0.3/weft-router error="it exited: exit status: 1"`, and shop still answered 200 from
31580 on 1.0.2. Back to 1.0.1 under two visitors' load, as a halted rollout points `current` at `previous`: 11,452 answered and none refused, and 1.0.1's
router held both sockets. A preview frozen before all this (`feature-login--shop`) woke for a bypass token through
that router, two handovers on, so the agent took its wakes; the token was revoked after.

The first run of the handover test found a visitor refused in about 20,000: hyper closes at once a connection it has
taken but not yet read a request from when told to stop, so a connection the old router took just before stopping
was closed under its request. A connection taken but not yet asked anything now has half the drain for its request
(`bins/router/src/serving.rs`), with a test that fails without it. Last run 7 December 2026.

## Last run

- Date: 2026-12-07
- Flow: The router moves to the next release (decision 0115): the e2e stack's router started from a releases folder on :8080 and :8443, `current` moved to the next release under four visitors' requests to shop, site and appsdk; 17,309 answered and none refused, both sockets held by the new process running the new release, the old one gone, and the minute's count 17,315 (the load and six checks, each once); a release that exits left the router serving; going back under load, 11,452 answered and none refused; a frozen preview woken through the router two handovers on
- Result: Pass, after a fix
