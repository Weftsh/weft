# 0018: HTTPS at the router, with certificates issued on the server

Date: 2026-12-02. Status: accepted.

## Question

The PRD: "Custom domain. Add domain → we show one DNS record pointing at the server → cert issued on the
server → live", the router does "TLS ... rustls, ACME", and "certs are issued on the server: the control plane
answers DNS-01 challenges for wildcard preview certs, so no DNS credentials leave us; custom domains use
HTTP-01". Until now the router spoke plain HTTP while the control plane handed out `https://` URLs. Which
hosts get certificates, from whom, and what happens while one is on its way?

## Decision

- **The router serves HTTPS beside HTTP** when given `WEFT_ROUTER_TLS_LISTEN` (`0.0.0.0:443` on an installed
  server, beside port 80). rustls, with its crypto provider named (ring) rather than left to the process; the
  certificate for each connection is the one for the name the browser asks for (SNI), and a name it has none
  for gets no handshake.
- **Certificates come from an ACME authority by HTTP-01**, Let's Encrypt unless `WEFT_ACME_DIRECTORY` says
  otherwise (`WEFT_ACME_ROOT` trusts a test authority's root, `WEFT_ACME_EMAIL` gives the account an address).
  The router answers `/.well-known/acme-challenge/<token>` on port 80 for any host. The authority is behind the
  `CertificateAuthority` port, with an adapter over instant-acme (`weft-adapter-acme`); the account is made
  once and kept in `<data>/acme-account.json`, readable by the router alone.
- **Which hosts**: every host in the routing table whose build is on this server, except names no public
  authority issues for (`.localhost`, `.local`, `.internal`, `.invalid`, `.test`, `.example`, and addresses).
  The router checks about every ten seconds, asks for one host at a time, renews 30 days before a certificate
  runs out. Before it asks Let's Encrypt for a public name, it looks the name up in DNS: no A/AAAA (or a lookup
  error) means it does not open an ACME order at all, does not count a refusal, and looks again after 20 seconds,
  so an operator still pasting the DNS record does not burn the authority's five failed validations per hour.
  Once DNS resolves it asks at once. A host the authority then refuses (DNS points elsewhere, or HTTP-01 fails)
  waits longer with each refusal in a row: 30 seconds, then 1, 2, 5 and 15 minutes, then an hour at most. A
  success, or the host leaving the routing table and coming back, starts the ACME wait again from 30 seconds.
  (Changed 19 December 2026: a flat hour held calculator.example.com without HTTPS for an hour after its DNS
  pointed here. Changed 21 December 2026: DNS pre-flight before the ACME order, from community report that five
  real HTTP-01 attempts in 8.5 minutes exhausted the budget while DNS was still unset.)
- **The authority is waited for within limits** (added 21 December 2026): 60 seconds for each thing it is asked, and
  90 for it to check a name and then to issue, asked again meanwhile. The router asks for one name at a time, so an
  authority that took a request and never answered held up every certificate on the server for as long as the
  connection stayed up. Past a limit it counts as unavailable, what was put up to prove the name is taken back, and
  the next name has its turn. The agent, asked to publish a DNS-01 value (decision 0101), has 120 seconds.
- **Certificates are kept in `<data>/certs/<host>.json`**, readable by the router alone, and loaded when it
  starts; a new one replaces the old for the next connection.
- **Plain HTTP goes to HTTPS once a host has a certificate** (308, path and query kept). Until then, and for
  names that cannot have one, the host is served over HTTP as before, so a new custom domain works from the
  moment its DNS points at the server. Apps are told how the visitor came (`X-Forwarded-Proto`), and preview
  sign-in sends people back over HTTPS. The server's own requests stay on plain HTTP: its crons and background
  jobs (decision 0056), and its smoke tests (decision 0084), sent from the server itself to the router beside it,
  follow no redirect and never cross a network.
- **No TLA+ model**: one router issues for its own server, one host at a time, and a certificate is swapped in
  by replacing one entry. Two servers asking for the same name can only cost a refusal (its DNS points at one
  of them), which the hour's wait bounds.

## How it is tested

The `CertificateAuthority` contract (`weft-testkit`) runs against a test authority with a root of its own
(`TestCa`), and the router's tests and the `https.feature` scenarios complete real TLS handshakes with a client
that trusts only that root. The instant-acme adapter passes the same contract against Pebble, Let's Encrypt's
test authority, on demand (`--features pebble`, see `crates/adapters/acme/src/pebble_tests.rs`), as other real
vendors' contracts run; that run has not been made yet, because the session that built this could not start
Pebble.

## What this leaves for later

- Wildcard certificates for previews by DNS-01, answered by the hosted control plane (the PRD's design). Until
  then each preview host gets a certificate of its own, and Let's Encrypt issues at most 50 a week for one
  registered domain, which a busy previews domain can reach.
- Certificates an operator brings (a wildcard of their own), HTTP/2, and ACME renewal information (ARI).
