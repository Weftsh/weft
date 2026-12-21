# 0208: weft.sh keyless micro-tools (WEF-64)

Date: 2026-12-21. Status: accepted.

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
