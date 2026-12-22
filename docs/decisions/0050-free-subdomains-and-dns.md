# 0050: Free subdomains point at the servers that serve them

Date: 2026-12-03. Status: accepted; being built.

## Question

The PRD: "Each app gets a free subdomain on our platform domain; previews live on a separate previews domain
on the Public Suffix List. We manage that DNS and point records at the customer's server." Self-hosters "get
DNS from their control plane or through a Dns adapter for their DNS provider (Cloudflare and Route 53 first)".
Apps had their names (`<project>.<platform domain>`, `<branch>--<project>.<previews domain>`) and the router
answered them, but nothing pointed those names at a server: a visitor's browser found nothing. What does the
control plane need to know, and how does it keep the records true?

## Decision

- **A server says where it is reached.** Each agent call carries its server's public address: the one the
  operator set (`WEFT_PUBLIC_ADDRESS`, for a server behind NAT), or else the local address of the agent's
  route to the control plane, which on a server with its public address on its own interface (DigitalOcean,
  Hetzner, Vultr and most others) is that address. It cannot be known when a cloud server's install runs (its
  address is given after), so the agent finds it each time it starts. The control plane keeps the last one,
  and `weft servers list` and the API show it.
- **The zone is derived, never edited.** The names to publish are those the routing table sends somewhere
  (production and each preview, on the platform and previews domains; never a custom domain, whose DNS is its
  owner's), each pointing at the addresses of the servers that route it. A private or local address is left
  out unless the operator allows it (`WEFT_DNS_PRIVATE_ADDRESSES`), so our domain never points into someone's
  network.
- **A `Dns` port publishes it**, behind which sit the control plane answering DNS for its own domains (for a
  self-hoster who delegates the domains to it), and providers' APIs (Cloudflare first, then Route 53). A loop
  on every control plane reconciles the published zone to the derived one, as the autoscaler's does: what is
  missing is set, what is wrong is replaced, what is not in the zone any more is removed.

## Built so far

- Servers report and keep their address (the first commit).
- The zone and the port (the second): `app_names` gives each project's names on our domains, the same ones
  the routing table serves (it uses them too); `wanted_zone` points each at the servers that route it,
  public addresses only, and `zone_changes` is what brings a published zone to it, never touching a name
  outside our domains. The `Dns` port publishes a name at exactly a set of addresses (none removes it), with
  a fake and a contract every publisher passes. `Names::reconcile` is one pass: it reads what is published,
  then where apps run, and writes each name that differs. Every control plane runs such passes with no lock
  between them, which `specs/tla/Names.tla` checks: a pass may write a stale answer, which the next pass
  corrects, and nothing else goes wrong. A pass reads the zone each time rather than trusting what it wrote,
  because an answer lost after a write would otherwise leave a removed app's name pointing at its old server
  for good (`NamesMC.must-fail-cached.cfg`).
- Weft's own name server (the third, `weft-adapter-nameserver`): the zone in memory, answered over UDP and TCP
  on one port with hickory-proto reading and writing the messages. It is an authority and nothing else:
  Weft's domains get A and AAAA records (60 s), SOA and NS at each domain itself, NXDOMAIN or an empty answer
  with the SOA otherwise; any other name is REFUSED and nothing is ever looked up for anyone, so it cannot be
  used to resolve or to amplify. Answers over UDP stay within 1232 bytes and go out truncated beyond, for the
  resolver to ask again over TCP; TCP takes 256 connections at once, each closed after 10 s without a whole
  question. Changed 21 December 2026: "or to amplify" did not hold for a query that was malformed. A question is now
  said back only when it is the one question of its query, an answer still too large once truncated is not sent, one
  host (an IPv4 address, or an IPv6 /64) holds 8 connections at most, and none lasts longer than 60 s. The fuzz target
  `name_server` holds the first two (decision 0117). A name server may not be named inside a domain it serves: its address would have to be glue only
  a registrar can hold, so the operator names it elsewhere (the control plane's own host by default).
- The loop (the fourth): with `WEFT_DNS_LISTEN` set, the control plane runs the name server and a pass at
  once, then one every 30 s and one whenever anything changes, here or, through the change feed, on another
  control plane, so a new branch's name resolves within moments of its deploy going live. The control plane's
  own host is the name server unless `WEFT_DNS_NAMESERVERS` names others; `WEFT_DNS_PRIVATE_ADDRESSES=1`
  publishes private addresses too, for a network of the operator's own. Changed 21 December 2026: the name server was
  two tasks nobody held, so one that ended (a panic as it printed to a full disk, say) left a control plane that answered
  no name and said it was well. The two are
  loops of the control plane's now, which stops, to be started again, when either ends; and what it says of answers it
  could not send is said once a minute, counted, and cannot panic.
- Cloudflare (the fifth, `weft-adapter-cloudflare`), for an operator whose domains are Cloudflare zones: each
  domain's zone is found by its name or its nearest parent's, and Weft's names go in as DNS-only A and AAAA
  records with a 60 s TTL, each carrying Weft's mark as its comment (comments are on every plan; tags are
  not). Weft lists, changes and removes only records with that mark, so the zone's other records are never
  touched, and a name moving between servers gets its new record before the old one goes. The token needs
  Zone → DNS → Edit on those zones and nothing else. A record another control plane made or removed a moment
  before is taken as done, not as an error.
- The control plane publishes there (the sixth) when given `WEFT_CLOUDFLARE_TOKEN` in place of
  `WEFT_DNS_LISTEN` (one or the other, never both: names live in one place). Passes that call a provider's API
  are at least two seconds apart, so a burst of changes stays well inside Cloudflare's 1,200 calls in five
  minutes; the control plane's own name server needs no such gap.
- Route 53 (the seventh, `weft-adapter-route53`), for an operator whose domains are Route 53 hosted zones:
  each domain's public zone is found by its name or its nearest parent's. Route 53 has no comments on records,
  so Weft marks each name it keeps as external-dns does, with a TXT record beside its A and AAAA records, and
  changes a name's records and its mark in one change batch, which Route 53 applies whole or not at all. A name
  where the owner has an A, AAAA, TXT or CNAME record of their own is refused, never taken over. Requests are
  signed here with SigV4 (hmac and sha2, held to signatures botocore makes), and answers read with xmlparser:
  no AWS SDK. The key needs `route53:ListHostedZonesByName`, `route53:ListResourceRecordSets` and
  `route53:ChangeResourceRecordSets`. A change Route 53 refuses because the name moved meanwhile, or a
  throttled call, waits for the next pass.
- The control plane publishes there (the eighth) when given `WEFT_ROUTE53_ACCESS_KEY_ID` and
  `WEFT_ROUTE53_SECRET_ACCESS_KEY` (with `WEFT_ROUTE53_SESSION_TOKEN` for a temporary key), again in place of
  the others. Its passes are five seconds apart at least: Route 53 takes five calls a second for a whole AWS
  account, other tools' included. A name a provider refuses (its owner's, say) no longer holds back the names
  after it in the same pass: it is logged once, when it starts being refused, and tried again on every pass,
  while a provider that cannot be reached ends the pass for the next one to finish.
- What a provider's API allows (changed 21 December 2026). A pass listed the zone twice (names, then challenges), after
  every change of any team's and as often as the least time apart let it, however many pages the zone had, so a zone of
  a few hundred names could spend what its provider allows, and until that came back no team's name moved. Now:
  - A pass lists the zone once, for names and challenges both (`Dns::listed`), and never keeps a listing for the next
    pass, which reads afresh what others may have changed (`specs/tla/Names.tla`).
  - Every publisher says what its provider allows (`Dns::ALLOWANCE`; the trait asks for it), and passes are as far apart
    as makes listing take half of it at most: two seconds for a zone of one page, 14 for a thousand names at
    DigitalOcean, which lists 200 records a call. The other half is for the changes and the operator's own tools.
  - A change asks the provider for something only when it would move something there: the control plane works out the
    zone from its own stores and compares it with what the last pass left. A job reported or a build started costs no
    call. What changes with nobody announcing it, here or at the provider, waits for the pass every 30 seconds, as before.
  - A provider that answers 429 is left alone for as long as its `Retry-After` says (five minutes at most), or five
    seconds, doubling to a minute, when it does not say; the log says which.
  - Names to remove go first in a pass, so a takedown never waits behind the names others are making.
  An operator with thousands of names on DigitalOcean sees changes take longer (a pass every minute and a half at six
  thousand); Cloudflare lists 5,000 records a call, and the control plane's own name server asks nobody.

## What this leaves for later

- Wildcard certificates for previews by DNS-01, answered through the same port (decision 0018).
- Pulling a failing server's records within seconds (the PRD's Phase 4), and edge mode's floating IP.

Changed 21 December 2026: the setting for a server behind NAT was the operator's to write into `/etc/weft/agent.env`, and
every install, an upgrade included, wrote that file without it, so the server's apps left DNS until it was added again.
An install now keeps that line, as it keeps the router's ports, and `self-host.sh` hands its server's agent the
`WEFT_ADDRESS` its operator gave. The address an operator connects to over SSH is not written there: it is known to reach
SSH and not the router, and a server with its public address on its own interface would stop following it when it changes.
