# 0064: The one DNS record a custom domain needs

Date: 2026-12-04. Status: accepted.

## Question

The PRD: "Custom domain. Add domain → we show one DNS record pointing at the server → cert issued on the server →
live." Adding a domain said only "point its DNS at the server running shop (an A or AAAA record, or a CNAME to its
address)": the owner had to find the server, its address and the right kind of record themselves. Which record does
Weft show, and when can it show one?

## Decision

- **A CNAME to production's own name, where DNS allows one and Weft publishes that name.** `www.shop.example` gets
  `CNAME www shop.<platform domain>`. Weft keeps that name pointed at whichever server runs production (decision
  0050), so the domain follows production when it moves and nobody touches their DNS again. It can be made before
  production runs anywhere: it resolves once it does.
- **An A record (AAAA for IPv6) to production's server, at a zone's apex or where Weft publishes no names.** DNS
  allows no CNAME at a zone's apex (`shop.example` itself), and a control plane with no `Dns` publisher
  (`WEFT_DNS_LISTEN`, Cloudflare or Route 53) leaves production's name resolving nowhere. The address is the one the
  server reported (decision 0050), private or not: the domain's DNS is its owner's, and a self-hoster's network is
  theirs. Production placed on a server points at that server; live and placed nowhere, at each online server of the
  team, as the zone does. Before then there is nothing to point at, and Weft says so rather than guess.
- **The apex is read from the Public Suffix List** (the `psl` crate in the domain layer: the list compiled in, no
  I/O). A record's name is given relative to its zone, as DNS providers ask for it: `www` in `shop.example`, `@` for
  the apex. A domain whose zone the list does not know is taken as one under a two-label zone, as browsers do.
- **The records come with the domain wherever it is shown**: `domains.add` and `domains.list` (API, CLI, MCP) and
  the dashboard's Domains tab. They are worked out each time, from where production runs now, never stored.

## Consequences

- An A record goes stale if production moves to another server. When this was decided apps did not move between
  servers (decision 0063); since decision 0071 they do, and a drain names each domain on an A record that has to
  change. The CNAME is why most never need to.
- When this was decided, a domain whose DNS was not yet right was not reported as such. Since decision 0098 each
  domain says where it stands, checked from outside. The router's certificate for it is issued over HTTP-01 once
  the record resolves (decision 0018).
