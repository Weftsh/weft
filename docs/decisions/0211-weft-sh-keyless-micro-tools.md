# 0211: weft.sh keyless micro-tools (WEF-64)

Date: 2026-12-21. Status: accepted. Changed the same day: whose address the rate is held by, and where (see the end).

## Question

How do weft.sh's public calculators and generators (Vercel savings, vercel.json check, VPS sizing, domain / SSL /
CAA readiness, Next.js Dockerfile, Deployed with Weft badge) talk to the control plane, how are they discovered by
agents, and what may a keyless domain tool never do?

## Decision

- **Same surface as WEF-62/63.** Every calculator or generator that needs a server is `POST /api/tools/<name>` on
  the control plane, proxied by Caddy on weft.sh (`handle /api/tools/*`). No API key. CORS open. About 30 requests
  per minute per client IP. Bodies are small and validated; HTTP 400 answers with a JSON Schema hint.
- **Source tagging.** Callers send `X-Weft-Tool-Source: web-widget` from site widgets, or omit it (default
  `agent-api`). Every 200 body echoes `source`. PostHog events (`weft_tool_*`) carry `source`, a truncated
  `user_agent`, and only non-sensitive properties (counts, grades, droplet slug — never domains, Dockerfile text,
  or PII).
- **Discovery.** `/llms.txt` documents every keyless route, request schema, and response shape. xtask holds those
  paths equal to `bins/control-plane/src/http/tools/mod.rs` and the Caddyfile. No handlers under `web/site/api/`.
- **Domain check is advice only.** `POST /api/tools/domain-check` parses the name with the domain layer and returns
  the DNS record shape from decision 0064 plus CAA for `letsencrypt.org`. It never resolves DNS, never opens
  TCP/TLS to the caller's host, and never reuses authenticated `DomainChecks` / `CertificateProbe` (decision 0111:
  a keyless POST must not make the control plane dial an address the caller named).
- **VPS sizing is pure.** Droplet list prices and Weft $5/$3 rates are hardcoded (same numbers as the savings tool).
  No live DigitalOcean sizes API from a keyless route.
- **Dockerfile generator is pure.** Emits a Next.js `standalone` multi-stage Dockerfile that listens on `PORT`. A
  root Dockerfile makes the project an image app (decision 0077); the tool says so.
- **Badge is static.** `GET /badge.svg` and `/tools/badge` need no control-plane route.

## Consequences

- New tools add a handler under `bins/control-plane/src/http/tools/`, a site page under `web/site/src/pages/tools/`,
  a schema imported by llms.txt, and scenarios in `specs/features/site/tools.feature`.
- A future DNS lookup option on domain-check would need a new decision and still must never dial resolved IPs.

## Changed 21 December 2026: the pages keep the promise too

The control plane's events never carried a domain, but weft.sh's own did: the domain checker put what a visitor typed
in the page's query, and its answer in a `data-` attribute, and PostHog's script sends the page's whole address with
each event and the attributes of what is clicked. A page now keeps what a visitor typed in its address's fragment
alone, so a link to it still works, and PostHog is told to leave fragments out of all it sends
(`disable_capture_url_hashes`, which reaches its requests for flags and its recordings, where `before_send` does not).
Every event then has each address in it cut to the page, its `utm_*` and a `ref` that is a word
(`web/site/src/scripts/reported-addresses.ts`), attributes are masked, and the tools that show what was typed are
marked `ph-no-capture`. `cargo xtask check` refuses a PostHog started without these.

## Changed 21 December 2026: whose address a tool's rate is held by

Each tool kept a limit of its own by the first address in `X-Forwarded-For`, which a visitor writes: one who made up
another each time had no limit, and on weft.sh, where nginx passes connections on to Caddy whole, Caddy saw 127.0.0.1
for everyone, so one visitor used up the rate of all.

- **One layer, in front of every tool.** `within_rate` in `tools/mod.rs` counts each visitor, 30 a minute a tool, before
  it reads the request. `cargo xtask check` refuses a tool's route added after it (`xtask/src/tools_proxy.rs`).
- **One place that says who a visitor is.** `bins/control-plane/src/visitors.rs`: the connection's own address, unless
  it is a proxy the operator named in `WEFT_TRUSTED_PROXIES` (none unless set), whose `X-Forwarded-For` is then read
  from the right, as a router reads it (decision 0056). At most 10,000 visitors are counted at once, an IPv6 one by
  its /64. The rule pack's `visitor-address-from-header` refuses that header read anywhere else. A tool MCP's keyless
  path calls in process (decision 0213) is asked for the visitor that path saw, handed on as a `Visitor`, which no
  header writes.
- **weft.sh.** Caddy reads the visitor's address from the PROXY header nginx's stream sends it and does not miss one
  that is not there, so the Caddyfile goes out first. Until a person has then done both of these on the server, every
  visitor of weft.sh still shares one rate, as before:
  1. nginx, and only once this Caddyfile is live there: `proxy_protocol on;` in the `stream` server that passes to
     `127.0.0.1:4443`. A Caddy without the file takes the header for a broken TLS handshake, and the site is down; so to
     go back to an older Caddyfile, take the line out of nginx first. It holds for every name that server passes on, so
     anything else behind it must read the header too, or be passed on by a server of its own.
  2. `WEFT_TRUSTED_PROXIES=127.0.0.1` in `/etc/weft/control-plane.env`, then a restart of `weft-control-plane`. After
     the first, not before: until nginx sends the header itself, a visitor may send one of their own in front of their
     handshake, and Caddy believes it.
- **Caddy 2.8 or later** on weft.sh: an older one demands the header from every connection. `install.sh` asks Caddy its
  version, refuses an older one or one that says none, and validates the file, all before anything is swapped. Then it
  reloads Caddy first: when Caddy does not take the file (the one that runs may be older than the one on disk), it keeps
  what it runs, the file before it is put back, and the deploy stops with nothing else changed
  (`xtask/src/deploy_scripts_tests.rs`). Run on 2.8.0, 2.8.4 and 2.11.9: with the header from 127.0.0.1 the control plane
  is told the address in it, without one it is told the connection's, and from any other address the header is no
  handshake and nothing is answered.

## Changed 21 December 2026: an answer stays small whatever was sent

The checker names each key by its path, and a file may give one long name to thousands of keys: 64 KB of `vercel.json`
was answered with 149 MB. A name is now shown to 200 characters and each list holds 200 notes, the last of which says
that there are more; the grade and the counts are still of every key. A deploy's warnings are held the same way, to the
50 the control plane keeps (`weft_domain::ConfigWarning`), and the deploy files' fuzz target holds both to it for any
file (decision 0117).
