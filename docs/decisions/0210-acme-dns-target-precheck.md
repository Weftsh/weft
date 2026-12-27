# 0210: ACME HTTP-01 waits until DNS points at this router

Date: 2026-12-21. Status: accepted; changed the same day, below: DNS delays an order and never forbids it. Changed
23 December 2026, at the end: a name Weft publishes itself is asked for by the control plane's word, not by a lookup;
and a name at the edge address that was refused is asked for again once that address is at another server.

## Question

During a zero-downtime cutover of `api.example.com` from another host (`198.51.100.10`) to Weft Edge
(`203.0.113.50`), the custom domain was attached to the Weft project before DNS flipped — the usual migration
order. `weft-router` saw that the name resolved to *some* A record and immediately fired HTTP-01 orders against
the old host. Five doomed Let's Encrypt validations tripped the per-hostname `failedValidation` / `rateLimited`
lockout right before DNS flipped. The ACME errors only went to the router's local stderr, so
`weft servers diagnose` and domain status never named the real problem. How does every future attach-before-cutover
keep Let's Encrypt's failed-validation budget intact, and how does an operator see the wait or refusal?

## Decision

- **DNS-target pre-check before every ACME HTTP-01 order.** The routing table carries the addresses visitors and
  ACME must hit this router at (`addresses`: the asking server's public address, and the team's edge address
  whenever edge mode is on — including for non-edge app servers, so `points_here` matches hosts that resolve to
  the edge; decision 0086). Before `CertificateAuthority::issue`, the router looks up the host's A/AAAA set. When
  those reachable addresses are known and the host resolves only to other IPs (still pointing elsewhere), it does
  **not** call the authority. It parks the host in `waiting_dns` for `DNS_RETRY` (20 s) with a recorded reason that
  names observed vs expected addresses. As soon as DNS flips, the next poll after that wait fires the first ACME
  order cleanly — zero wasted `failedValidation` quota, no 30 s→1 h refusal backoff from doomed orders. A held claim
  must keep saying the server's public address (agents already do on every hello): omitting it clears the record and
  would change `addresses`, so the claim would answer `changed` instead of holding.
- **Cloudflare anycast is ready when allowed.** Hosts whose resolved addresses are exclusively Cloudflare anycast
  (decision 0102) pass the gate when Cloudflare-in-front is enabled for that host in `RoutingTable.firewalls`, or
  when the host already has a loaded certificate being renewed. Unrelated non-Cloudflare addresses still park in
  `waiting_dns`.
- **Resolve-only fallback when no local public addresses are configured.** Local/dev and tests with an empty
  `addresses` list keep the older gate: any A/AAAA is enough (same as before this decision). Test authorities that
  ask for any name still skip DNS entirely.
- **Per-host TLS/ACME standing on the wire.** The router records `active` (with expiry), `waiting_dns` (observed vs
  expected), or `refused` (last ACME error text, failure count, `retry_at`) per host, puts it in `load.json`, and the
  agent sends it on `POST /v1/agent/apps` (`AppsReport.tls`). The control plane keeps it on the server's last apps
  word. `weft servers diagnose` (human and `--json`) and `GET /v1/projects/{project}/domains` (`status_detail`)
  surface that standing when the router has a concrete wait or refusal. A domain already `live` is not overwritten
  by a stale wait; an `active` word from one server wins over another server's `waiting_dns` / `refused`. Changed 21
  December 2026: only the servers a visitor of the project's production reaches are asked, which are its home, the servers
  it is spread to, both ends of a move under way, one it moved off that still forwards the domain, and the team's edge:
  those whose own routing table names the domain.
  Any server of the team could hide a refusal, or write the sentence shown as Weft's.

## Why

- Resolving to *any* address is not the same as resolving to *this* router. Attach-before-cutover is the safe
  migration workflow; burning Let's Encrypt quota against the old host is a production incident, not an operator
  mistake.
- Short DNS retries (20 s) recover within one TTL tick of a flip without the ACME refusal ladder.
- Operators and agents need the same words the router already knows: diagnose and domain status must not leave ACME
  errors only on a remote stderr.

## How it is proved

- Router tests: a host pointing only at a foreign IP never calls `issue`; once DNS flips to a reachable address, the
  next poll after `DNS_RETRY` asks once and keeps the certificate; status reports observed vs expected while waiting;
  Cloudflare anycast passes with firewall or renewal; unrelated IPs still wait.
- Control-plane tests: a non-edge server in an edge-enabled team receives the team edge IP in `RoutingTable.addresses`.
- Existing unresolvable-DNS and ACME-backoff tests still hold; `asking_for_any_name` still skips the pre-flight.
- Diagnose and domain list carry `TlsHostStatus` / enriched `status_detail` from a fresh apps word (decision 0210).

## Changed 21 December 2026: what a server says is held to a size

A review found that the control plane kept whatever a server's agent sent as `AppsReport.tls`, and read it back once
for each app the server serves: a word of 1.9 MB beside 500 revisions was most of a gigabyte in a process every team
shares, read again with each list of servers, deployments and domains.

- **`weft_domain::ServerTls` holds a server's word**, as it is taken and again as it is read from the database: at most
  1,000 hosts, those with something wrong first, 500 characters of why, and 16 addresses of each kind, each an address.
  A host longer than a name can be and a state that is not one are left out. Its fields are read only through it, so
  no other path brings more.
- **Postgres answers a server's word once**, with the first of its apps' rows, still in one query.

## Changed 21 December 2026: a pre-flight may delay an order, never forbid it

The same review found that the pre-check above failed closed on a guess. What a server knows of its own addresses is
what its agent said and what the team's edge is: a server behind NAT says a private address public DNS never names; one
behind a load balancer, an outbound address, or Cloudflare is reached at addresses nobody told it; one with IPv4 and
IPv6 says one of them; and an app that moved or spread here is reached through the server DNS still names, which passes
the authority's challenges on (decisions 0071 and 0178, which this decision broke and did not mention). Each of those
hosts was parked for good, renewals too, so its certificate would have run out with `active` still shown. Now:

- **When the authority is asked is one pure function** (`weft_domain::certificate_orders::due`) of the certificate, the
  last refusal, since when DNS has held the host back, and where the name leads. Whatever DNS and the address list say,
  a host that lacks a certificate reaches the authority within the hour; it is never asked for sooner than its refusals
  allow; and a name that leads elsewhere is never asked for at once. Property tests hold all three over any answers.
- **A certificate in force is renewed whatever DNS says**, on the ladder of decision 0018. It was issued through whatever
  is in front of the server.
- **Where a name leads has three answers, not two** (`leads`). *Here*: at the server's own address, the edge's, that of
  the server its app is moving here from or of another server running the app (`RoutingTable::challenges_passed_by`), or
  at Cloudflare where the project says Cloudflare is in front (decision 0102). It is asked for at once, then as its
  refusals allow. *Elsewhere*: no record, or public addresses that are none of those, in a family every one of those
  servers said its address in. It is looked up again every 20 s, asked for at once when that changes, and once an hour
  until then: one of the five failed validations Let's Encrypt forgives a host in an hour, so the cutover above still
  has the rest. *Unsure*: everything else. The server knows no public address of its own, or its operator named the
  proxies in front of it (`WEFT_TRUSTED_PROXIES`, decision 0056); the name is at Cloudflare with no word of it, at a
  server that forwards other apps here, as one an app moved off long ago does for a domain left on its address, or at
  an address only this server's own resolver would give (a hosts file); or it has an AAAA record this server does not
  know, which the authority asks at before any A record. It is asked for at once, then at most four times an hour, where
  the ladder of decision 0018 alone asks six times in the first half hour.
- **The control plane sends only public addresses** in `addresses`. An older router told none keeps to its older rule,
  any A or AAAA; a newer router told a private one by an older control plane counts it as none.
- **`active` means a certificate in force serves the host.** One that ran out is `expired`, or said as what keeps its next
  one; one whose renewal is refused or waits is `active` with `detail`, `failures` and `retry_at` beside it. Domain
  status takes no server's word for `active` past the certificate's end.
- **A certificate is ordered again only when one is needed.** A wildcard clears its hosts' refusals only while it covers
  them (15 days left, one `covered` that every reader shares); one near its end used to clear them every ten seconds, and
  each preview was then ordered every ten seconds. A certificate that cannot be written, as on a full disk, is served
  from memory, said beside `active`, and written again on the ladder of decision 0018 with no new order; one that cannot
  be read counts as a refusal. Each used to be ordered again every ten seconds, and Let's Encrypt issues five of the
  same in a week.

## Changed 21 December 2026: whose word a domain's status takes, and for what

- **A router's words say only why a certificate is missing** (`DomainStatus::explained_by`): they stand for the reason of
  `certificate`, and of `cloudflare` where production serves none. They used to replace the detail of every status but
  `live`; for `elsewhere` that detail is where the domain points, so the cutover above read "It points at
  api.example.com: waiting for DNS to point here before asking the authority".
- **Only a server that runs the app is believed.** A server's word on a domain counts where that server's own routing
  table names the domain, so where it runs the project's production, or an app moving or spread through it. Any server
  of the team could say what it liked of any of the team's domains, `active` for all is well included.
- **What is kept is plain text.** A host is a host's name or is left out, and a control character or one that turns text
  the other way is a space: the words are printed on terminals and drawn on pages.

## Changed 21 December 2026: one name's lookup does not hold up the rest

Hosts were looked up one after another with no limit of Weft's own, and every wait was counted from when the pass over
them began. A name whose name servers do not answer kept each pass half a minute, and a slow authority made the waits of
the hosts after it start in the past. Names are now looked up sixteen at a time, five seconds each at most, a name that
takes longer being one with no record; orders still go one at a time; and each host's waits are counted from when it was
looked at, or refused.

## Changed 23 December 2026: Weft's own names go by the control plane's word

The first deploy of a new project could wait up to an hour for HTTPS. The server's resolver was asked for the name before
the control plane had published it, remembered "no such name", and the router held the certificate as for a custom domain
whose owner has yet to make the record. For a name Weft publishes itself (decision 0050) the rule is now as follows;
issues #421 (the record and the table) and #422 (the router) build it.

- **A names pass that ends brings the store's record of a name to what it found or wrote at the provider**: the
  addresses the name is published at. It does so also when it changed nothing there. A name the provider refused is not
  recorded.
- **The routing table carries those addresses, the word, or nothing.**
- **With a word, the router goes by it and not by its own lookup.** If it leads to this router, the authority is asked at
  once. After a refusal, it is asked again 1 minute after the first in a row, and 20 minutes after each later one.
- **With no word it is as before**: the name is looked up, and where that finds nothing, asked for once an hour. So is a
  name whose word leads to another server.

Why:

- **Weft's own names differ from custom domains** because the control plane made the record. It knows more of it than the
  server's resolver, which may go on remembering for as long as the zone says that there was no such name.
- **The table carries addresses and not yes or no**, so that the router judges them as it judges a lookup. The name of an
  app that just moved here still leads to the server it left until a pass has moved it, and is not asked for before.
- **A name with no word is looked up, and not held until it has one**: somebody may keep that name at the provider by hand, so
  that Weft's own write is refused, and it may well lead here.
- **A pass records also when it changed nothing**, because the control plane that published the name may have died before
  it recorded it. Every later pass finds the name right, and would leave it without a word for good.
- **20 minutes and not 15**, because the provider's name servers may answer later than its API, and every order made in
  between is refused. Orders at 0, 1, 16, 31 and 46 minutes are the five failed validations Let's Encrypt forgives a name
  in an hour. At 0, 1, 21, 41 and 61 no hour has more than four, and an hourly order made just before the word came is
  the first of the row, so it adds none.

`specs/tla/CertificateOrders.tla` holds this, with a version that breaks for each of the ways above it could go wrong.

## Changed 23 December 2026: a refusal at the edge address is asked again for once the address has moved

A failover starts an app on another server at once, and the edge address (decision 0086) follows some seconds later. The
router there asks for the app's certificate, the name leads to an address still routed to the dead server, and the
authority refuses. The name leads to the same address before and after the move, so nothing told the router that it was
worth asking again: walked on the real programs, visitors waited 48 seconds after the address had moved, and with waits
of 20 minutes it could be that long. The rule is now as follows.

- **Every server's routing table says where the edge address is** (`RoutingTable.edge_at`): the address, and the server
  the provider was last read to have it at. While the address is being moved it names no server. After the provider's
  yes to a move, the control plane that asked reads the address again every 2 seconds, for at most 20, and the team's
  servers are told as soon as what the table says of it changes. Such a read asks for no move and takes no lock: a
  provider may take half a minute to answer, and the lock is one of a few connections to the database (0244). What it
  found is written only while the edge's record is as it was before.
- **A refusal remembers the server the table named when the order began**, or that it named none.
- **When the table names a server, and another than that, the name is asked for at the router's next look.** If that is
  refused too, it counts on in the row. A table that names no server ends no wait.
- **Otherwise it waits as a name with a word does**: 1 minute after the first refusal in a row, 20 minutes after each
  later one.
- **Never a fifth in an hour**: while four refused orders of the name lie in the last 60 minutes, it is not asked for.
- It is so on every server of the team, not only on the one that took the address: that one passes the authority's
  challenge on to where the app runs, so an app on a fourth server waits for the same move.

Why:

- **The word comes from a read at the provider, and not from the record of the holder.** The record says where the
  address should be, before the provider is asked. Even the provider's yes comes before it has moved it, and the move
  may fail. A router told then would ask at once, be refused at the old server, and wait 20 minutes with no newer word
  to come.
- **A refusal is asked again for, and orders are not held while the address is elsewhere.** With a holder that works, an
  order for an app on another server succeeds through it. The router cannot tell a dead holder from a working one, so
  holding its orders would stop those that need no move.
- **It remembers the word from when the order began.** An order that was under way as the address moved was refused at
  the old server, whatever the table says when the answer comes.
- **Four is a hard count.** Each move may set off an order, and an address may move often. Let's Encrypt forgives a name
  five failed validations an hour, and after that nobody gets a certificate for it for a while. The waits alone keep
  under that only while no move ends one early.
- **A server that is cut off from the control plane hears no word, and waits out its refusals.** Its table names the
  server it last heard of, and it asks after 1 and then every 20 minutes, never more than four times an hour. So does
  one whose table missed that the address left a server and came back.

`specs/tla/EdgeCertificates.tla` holds this, with a version that breaks for each of the ways above it could go wrong.
