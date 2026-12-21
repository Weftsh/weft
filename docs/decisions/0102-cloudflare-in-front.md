# 0102: Cloudflare in front of a project's custom domains, in one step

Date: 2026-12-07. Status: accepted.

## Question

The PRD, "Operating model": "Every app gets a documented, one-click 'put Cloudflare in front' option." A server Weft
installs is a plain machine with a public address: no cache in front of it and no shield against a flood. Cloudflare
gives both to any domain whose DNS it serves, once its record is proxied ("orange-clouded"). Proxying works today
without Weft doing anything, but two things then go wrong: every request reaches the router from Cloudflare's
addresses, so a project's firewall, rate limit and access log (decision 0056) see Cloudflare rather than the visitor;
and the server still answers the domain to anyone who connects to it directly, so Cloudflare's firewall and limits
are one `curl --resolve` away from being walked around. What does the one click do, and where does it live?

## Decision

- **It is a setting of the project's firewall, for its custom domains.** `weft firewall cloudflare <project> on` (or
  `off`), `firewall.cloudflare` in the contract, so the API, the CLI, MCP (`set_cloudflare_in_front`) and the
  dashboard's Domains tab have it alike. `firewall.show` says whether it is on. It is kept
  with the project's firewall rules (a `cloudflare` word beside them in `projects.firewall_rules`), changed under the
  same row lock, and reaches routers in the routing table with the firewall: the project's firewall entry names the
  custom domains Cloudflare is in front of.
- **Only Cloudflare reaches those domains.** For a host Cloudflare is in front of, the router answers only a request
  that reached Weft from one of Cloudflare's addresses; any other gets 403, "<domain> is served through
  Cloudflare." "Reached Weft from" is the address the router already works out (decision 0056): the
  connection's, or the one a proxy the server trusts forwarded, so the team's edge servers and the servers forwarding
  an app that moved (decisions 0071 and 0086) pass Cloudflare's address on as they pass a visitor's. An ACME
  authority's HTTP-01 challenge is answered before this, as before every firewall rule (decision 0018), so a
  certificate is issued whether the authority comes through Cloudflare or straight to the server.
- **Cloudflare is believed about the visitor, and nobody else.** A request for such a host from one of Cloudflare's
  addresses has `CF-Connecting-IP`, which Cloudflare writes, read as the visitor's address, for the project's firewall,
  its rate limit, its access log and the `X-Forwarded-For` the app is told. From any other address the header is
  never read, and for Weft's own names (`<project>.<domain>`, previews), which no customer's Cloudflare zone serves, it
  is never read at all: a Cloudflare account other than the domain owner's reaches a domain only through the zone that
  serves it, so whoever writes `CF-Connecting-IP` for these hosts is the owner's Cloudflare.
  Changed 21 December 2026: an app is sent `CF-Connecting-IP`, `CF-IPCountry` and Cloudflare's other words about the
  visitor only on a request that reached Weft from Cloudflare or a proxy the server trusts; from anyone else they are
  taken off, on every host (decision DRAFT-what-an-app-is-told-of-a-request).
- **Cloudflare's addresses are Weft's to keep current.** Its published ranges (cloudflare.com/ips, 15 IPv4 and 7 IPv6
  ranges today) are a list in `weft-domain` (`cloudflare::RANGES`), with a test that each reads; Cloudflare announces a
  change ahead of making it, and a release of the router carries it. Nothing fetches them at run time: the router dials
  out to nobody but its agent and its authority.
- **Weft's own names stay as they are.** A project's `<project>.<domain>` and its previews keep being served to
  everyone, since they are Weft's names, in Weft's zone, which no customer can put behind their Cloudflare. So the
  server can still be reached around Cloudflare by those names, and the setting says so: what it shields is the
  custom domain, whose visitors, cache and firewall are the customer's.
- **The steps are documented where people look.** weft.sh/docs has the guide (decision 0102's steps: make the record
  Weft shows with the proxy off, wait until Weft says the domain is live, turn the proxy on with SSL/TLS set to Full
  (strict), then turn Cloudflare in front on), and each of the project's domains says when it resolves to Cloudflare
  (`through Cloudflare`), which Weft cannot see past: it says production answers once Cloudflare's record names
  production.

## What this leaves out

- Cloudflare's Authenticated Origin Pulls (a client certificate Cloudflare presents to the origin). Checking it would
  tell the owner's Cloudflare from anyone else's beyond what the zone already does, but each zone's certificate is
  uploaded at Cloudflare by its owner, which no one click can do.
- Changing anything at Cloudflare for the owner. Weft holds no credentials for a customer's DNS (decision 0098), and
  the proxy, the SSL/TLS mode and the cache rules are theirs.
- Weft's own names behind Cloudflare. That is the operator's zone, and an operator can proxy it at their Cloudflare
  and name its ranges in `WEFT_TRUSTED_PROXIES` today.
