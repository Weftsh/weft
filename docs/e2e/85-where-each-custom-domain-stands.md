# 85. Where each custom domain stands

The e2e stack (`WEFT_E2E_HTTPS=1 tools/e2e/up.sh`), whose control plane checks custom domains with
`WEFT_DOMAIN_RESOLVER=127.0.0.1:5354` (the DNS stand-in, records made at :4708) and `WEFT_DOMAIN_HTTPS_PORT=8443`,
trusting the stack's throwaway authority (`$E/ca`) as browsers trust Let's Encrypt; srv_a's router serves HTTPS on
:8443 with the certificates in `data-a/certs`. shop's production is live on srv_a, at 127.0.0.1
(`WEFT_DNS_PRIVATE_ADDRESSES=1`).

```sh
source tools/e2e/env.sh
dns() { curl -s --noproxy '*' -XPOST http://127.0.0.1:4708/_stand-in/records -d "$1"; }
H=$(host shop.weft.localhost)       # its free address, taken before a domain is verified
$W domains add shop www.shop.example.com                    # no record yet
dns '{"name":"shop.example.com","cname":"cname.vercel-dns.com"}' && $W domains add shop shop.example.com
dns '{"name":"www.shop.example.com","cname":"'$H'"}' && $W domains list shop   # again 20 s later
tools/e2e/cert.sh www.shop.example.com && $W domains list shop                               # 20 s later
dns '{"name":"inside.example.com","a":["10.0.0.7","169.254.169.254"]}' && $W domains add shop inside.example.com
dns '{"name":"down.example.com","servfail":true}' && $W domains add shop down.example.com
dns '{"name":"www.shop.example","cname":"'$H'"}' && $W domains add shop www.shop.example
dns '{"name":"shop.example.com","a":["127.0.0.1"]}'
$W domains list shop; $W domains list shop --json            # and MCP's list_domains
```

Adding `www.shop.example.com` gave its record, `CNAME www.shop shop.weft.localhost` at example.com, and "DNS has no
record for it yet: make the record shown."; `shop.example.com`, still a CNAME to Vercel, "It points at Vercel
(cname.vercel-dns.com): change it to the record shown." Once `www.shop.example.com` pointed at shop's name, the list
still said `waiting` (the check kept from a moment before), and 20 s later `certificate`, "nothing answered HTTPS at
127.0.0.1". With its certificate on the router it read `live`, with no sentence under the table, and curl, trusting
the authority, had 200 from https://www.shop.example.com:8443/. `inside.example.com` read `elsewhere`, "It points at
10.0.0.7, 169.254.169.254", and no check connects to either: HTTPS is asked of production's own addresses alone;
`down.example.com` `unchecked`, "the resolver answered Server Failure"; `www.shop.example` `http`, "Live over HTTP: it
points at production, and no public authority issues certificates for its name."; and `shop.example.com`, now an A
record at 127.0.0.1, `certificate`, "HTTPS at 127.0.0.1 has no certificate for shop.example.com yet". `--json` and
MCP gave each `status` and `status_detail`. Checking all five afresh took 16 ms; read again within 20 s, 11 ms.
The first run found the router's refusal printed raw ("received fatal alert: AccessDenied"); the probe now says it
has no certificate for the name yet, as for every other way a server refuses one.

In the dashboard, signed in as octocat, shop's Domains tab gave each domain a badge beside it: "Live" alone for
`www.shop.example.com`; "No certificate yet", "Points elsewhere", "Live over HTTP" and "Not checked" for the others,
each with the CLI's sentence above its record. At 1280 and 390 px, light and dark, nothing scrolled sideways; the first
look at 390 px found Remove dropping under a long domain, so the badge now wraps under the domain and Remove stays at
the top right. Last run 6 December 2026.

## Last run

- Date: 2026-12-06
- Flow: Where each custom domain stands: shop's domains checked by the control plane through a DNS stand-in (`tools/e2e/dns.mjs`) and HTTPS on the router's :8443, against a throwaway authority; one with no record `waiting`, one at Vercel `elsewhere` naming Vercel, one pointed at production `certificate` until its certificate was served, then `live` (and a visitor's HTTPS 200), one at 10.0.0.7 and 169.254.169.254 `elsewhere` and never connected to, one DNS failed for `unchecked`, one under `.example` `http`, and one whose A record reaches production with no certificate for it; the same in `weft domains add`, `list`, `--json` and MCP's `list_domains`, and as badges on the dashboard's Domains tab; each check kept 20 s
- Result: Pass (decision 0098), after a fix: Weft's own router refuses a name it has no certificate for with the alert `AccessDenied`, which the probe printed raw
