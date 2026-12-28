# 74. Edge mode

The Hetzner stand-in (`tools/e2e/cloud.mjs`, with its floating IPs), a control plane in memory on :4790 built from
this tree, and two servers made in the stand-in with `weft servers create hetzner`. Each server ran this tree's real
agent and router as root: A on 127.0.0.2 and B on 127.0.0.3, each router on ports 8091 and 8443.
`/usr/local/lib/weft/edge-addresses` was a stand-in that does nothing, so the agents reported themselves ready to hold
the address without adding it to this machine's interface. `acme/site` was deployed and placed on B. B's router held
a certificate for `site.weft.localhost` from a throwaway CA, since its ACME directory pointed nowhere. On loopback, a
connection from this machine to 127.0.0.3 leaves from 127.0.0.1, so B could not tell A's connections from anyone
else's. For the run, `ip route add local 127.0.0.3/32 dev lo src 127.0.0.2 table local` made A's leave from A's own
address; it was removed afterwards.

```sh
HCLOUD_TOKEN=e2e-hetzner $W clouds connect hetzner --region fsn1 --max-servers 4
$W servers create hetzner                   # twice: A and B, each agent started with its id
$W projects create site --repo acme/site && $W deploy site
$W firewall block site 127.0.0.4
$W edge enable --cloud hetzner && $W edge
curl --resolve site.weft.localhost:8443:127.0.0.2 --cacert ca.pem https://site.weft.localhost:8443/  # weft-bare-host: own control plane (#1554)
curl --interface 127.0.0.4 --resolve site.weft.localhost:8443:127.0.0.2 --cacert ca.pem https://site.weft.localhost:8443/  # weft-bare-host: own control plane (#1554)
curl -H 'Host: site.weft.localhost' http://127.0.0.2:8091/  # weft-bare-host: own control plane (#1554)
python3 proxied.py 127.0.0.5 8443 ca.pem    # a PROXY header naming 198.51.100.7, then TLS, straight to B
python3 proxied.py 127.0.0.2 8443 ca.pem
```

`weft edge` said "Every app answers at 95.217.0.53 (hetzner), held by" A, "with" B "standing by". Each agent wrote the
address to `edge/addresses` in its data folder. A's routing table carried the address and passes for
`site.weft.localhost` and `main--site.preview.weft.localhost` to 127.0.0.3. B's carried the address alone, and each
server believed the other as a forwarder.

- Through A, HTTPS for site answered 200 "site v1" with site's own certificate, which openssl checked against the
  throwaway CA. A holds no certificate for site, so the connection was passed on whole.
- From 127.0.0.4, the address site's firewall blocks, B refused it with 403, reading the visitor from A's PROXY
  header.
- Port 80 through A was sent on to B. B answered 308 to HTTPS, as it does for anyone: plain HTTP goes to HTTPS
  before anything else, the firewall included (decision 0018).
- A PROXY header sent to B from 127.0.0.5 was closed at once. The same header from 127.0.0.2 was believed, and B
  answered 200.

Then a second control plane on :4793 from this tree. It served the dashboard built from this tree, signed people in
through the GitHub stand-in and made servers in the same Hetzner stand-in.

- Signed in as octocat, the Servers page had an "Edge address" section under the cloud accounts. It said each app
  answers at its own server's address, and what edge mode would give, with "Turn on in Hetzner".
- With two servers made there that had not called in, turning it on was refused with "edge mode needs two of your
  servers in hetzner that are online and take production: 0 are".
- Both servers then called in as agents ready for the address (played by hand). Turning it on from the page gave
  95.217.0.59, held by the 4096 MB server with the 2048 MB server standing by. The address and the ids were drawn as
  code, and a notice said to point each custom domain's A record there.
- Turn off asked for the address to be typed. Once it was, the section said when the address goes back to Hetzner,
  and the next pass gave it back.
- `weft clouds disconnect hetzner`, and the dashboard's Disconnect, were refused while edge mode was on, saying to
  turn it off with `weft edge disable` first. After turning it off, both were refused again, naming when the address
  goes back. After that time disconnect was refused only for the two servers, and once they were destroyed it
  disconnected.

The section off, on and turned off, and both refusals to disconnect, were looked at at 1280 and 390 px, the on state
in dark as well; nothing scrolled sideways. Last run 6 December 2026.

Three servers, with agents cut off from the control plane or whole servers gone: flow 200.

## Last run

- Date: 2026-12-06
- Flow: Edge mode: the Hetzner stand-in's floating address on two servers' real agents and routers, every app answering at it; HTTPS for site through the holder passed on whole to the server running it (site's own certificate, 200), a visitor site's firewall blocks refused there (403) by the address the PROXY header named, and a PROXY header from anyone but an edge server closed; port 80 through the holder sent on; the dashboard's Edge address section off, on and turned off at 1280 and 390 px, and refused with too few servers; disconnecting the account refused while it holds the address
- Result: Pass
