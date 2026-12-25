# 91. Cloudflare in front

A project behind Cloudflare's proxy should answer on its custom domains to Cloudflare alone, and believe Cloudflare
about who each visitor is (decision 0102). The router trusts 127.0.0.1 as a proxy here, as it trusts an edge server,
so a request's `X-Forwarded-For` sets the address it reached Weft from.

```sh
WEFT_TRUSTED_PROXIES=127.0.0.1/32 tools/e2e/router.sh
weft firewall cloudflare shop on; weft firewall show shop
curl --noproxy '*' -H 'Host: www.shop.example' http://127.0.0.1:8080/                         # reached directly
curl --noproxy '*' -H 'Host: www.shop.example' -H 'X-Forwarded-For: 104.16.0.1' \
  -H 'CF-Connecting-IP: 198.51.100.4' http://127.0.0.1:8080/                                 # through Cloudflare
weft firewall block shop 198.51.100.0/24; weft firewall cloudflare shop off; weft firewall cloudflare shop orange
```

With it on, `firewall show` said "Cloudflare is in front of its custom domains: they answer Cloudflare alone" and
`--json` carried `"cloudflare": true`. www.shop.example answered 403 "www.shop.example is served through Cloudflare."
to a request reached directly and to one forwarded from 203.0.113.9 naming 203.0.113.5 in `CF-Connecting-IP`; from
104.16.0.1 and from 2606:4700::1, both Cloudflare's, it answered the app (200). With 198.51.100.0/24 blocked, a request
from 104.16.0.1 naming 198.51.100.4 got the firewall's 403 "This site does not take requests from your address." and one
naming 203.0.113.5 got 200; on shop.weft.localhost, Weft's own name, the header was not believed (200 from 104.16.0.1
naming 198.51.100.4) and 198.51.100.4 reaching it directly was refused. Off, www.shop.example answered a direct request
200 again; `orange` exited 3 with "`orange` is not on or off". MCP's `set_cloudflare_in_front` turned it on and off,
and `get_firewall` showed it; the activity log has each change as `firewall.cloudflare`.

Then where a domain behind Cloudflare stands, on the stack started with `WEFT_E2E_HTTPS=1` (as flow 85):

```sh
dns '{"name":"www.shopcf.com","a":["104.21.48.1","172.67.150.2"],"aaaa":["2606:4700:3030::6815:3001"]}'
$W domains add shop www.shopcf.com
tools/e2e/cert.sh www.shopcf.com && sleep 21 && $W domains list shop    # and --json, and MCP's list_domains
```

Adding it said "Through Cloudflare: it resolves to Cloudflare, which Weft cannot see past, and production serves no
certificate for it yet (HTTPS at 127.0.0.1 has no certificate for www.shopcf.com yet): Cloudflare's Full (strict) mode
needs one, so turn the proxy off until it is live." and the list gave it `cloudflare`. With its certificate on the
router, 21 s later: "... and production serves a valid certificate for it, as Cloudflare's Full (strict) mode needs.",
`--json` and MCP `status` `cloudflare` with no `status_detail`. The probe named production's own 127.0.0.1, the
address it asked (the feature holds that Cloudflare's are never asked). shop's Domains tab, signed in as octocat, gave it a "Through Cloudflare" badge and the same
sentence above its record, at 1280 and 390 px with nothing scrolling sideways.

The switch in the dashboard, signed in as octocat, driven by Playwright with each step's answer read:

```sh
curl --noproxy '*' --resolve www.shopcf.com:8443:127.0.0.1 --cacert /tmp/weft-e2e/ca/ca.pem https://www.shopcf.com:8443/
```

With Cloudflare not in front, shop's Domains tab said "Cloudflare is not in front of shop yet: its custom domains still
answer every address, so Cloudflare's firewall and cache can be gone around." above the list, beside a "Put Cloudflare in
front" button marked for a person to confirm. Pressing it took the prompt away and `weft firewall show shop --json`
carried `"cloudflare": true`; the Access tab's Cloudflare row read "In front of its custom domains: they answer Cloudflare
alone, and Cloudflare is believed about who each visitor is." with "Take Cloudflare away", and pressing that read "Off:
its custom domains answer every address." and brought the prompt back on the Domains tab. Pressed from the Access tab,
the request above answered 200 (shop v3) before, 403 "www.shopcf.com is served through Cloudflare." 435 ms after
"Put Cloudflare in front", and 200 again 208 ms after "Take Cloudflare away". Both tabs, before and after, at 1280 and
390 px, with nothing scrolling sideways.
Last run 7 December 2026.

## Last run

- Date: 2026-12-07
- Flow: Cloudflare in front: `weft firewall cloudflare shop on` (and MCP's `set_cloudflare_in_front`); www.shop.example then answers only requests reaching Weft from Cloudflare's addresses (403 "served through Cloudflare" to anyone else), Cloudflare's `CF-Connecting-IP` believed for the project's blocks, ignored on shop.weft.localhost; `firewall show` and `--json` say so; off answers everyone again; `orange` refused; a domain at Cloudflare's addresses read `cloudflare` in the CLI, `--json`, MCP and the Domains tab ("Through Cloudflare"), first with production's missing certificate named, then, once the router had one, saying production serves a valid certificate for it; in the dashboard, the Domains tab offered "Put Cloudflare in front" while it was off, and the Access tab's Cloudflare row turned it on and off, the router refusing 127.0.0.1 for www.shopcf.com within half a second of each press
- Result: Pass (decision 0102)
