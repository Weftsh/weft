# 0210: ACME HTTP-01 waits until DNS points at this router

Date: 2026-12-21. Status: accepted.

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
  by a stale wait; an `active` word from one server wins over another server's `waiting_dns` / `refused`.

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
