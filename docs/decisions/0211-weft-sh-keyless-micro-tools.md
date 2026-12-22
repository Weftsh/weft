# 0211: weft.sh keyless micro-tools (WEF-64)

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

## Changed 21 December 2026: the pages keep the promise too

The control plane's events never carried a domain, but weft.sh's own did: the domain checker put what a visitor typed
in the page's query, and its answer in a `data-` attribute, and PostHog's script sends the page's whole address with
each event and the attributes of what is clicked. A page now keeps what a visitor typed in its address's fragment
alone, so a link to it still works, and PostHog is told to leave fragments out of all it sends
(`disable_capture_url_hashes`, which reaches its requests for flags and its recordings, where `before_send` does not).
Every event then has each address in it cut to the page, its `utm_*` and a `ref` that is a word
(`web/site/src/scripts/reported-addresses.ts`), attributes are masked, and the tools that show what was typed are
marked `ph-no-capture`. `cargo xtask check` refuses a PostHog started without these.

## Changed 21 December 2026: an answer stays small whatever was sent

The checker names each key by its path, and a file may give one long name to thousands of keys: 64 KB of `vercel.json`
was answered with 149 MB. A name is now shown to 200 characters and each list holds 200 notes, the last of which says
that there are more; the grade and the counts are still of every key. A deploy's warnings are held the same way, to the
50 the control plane keeps (`weft_domain::ConfigWarning`), and the deploy files' fuzz target holds both to it for any
file (decision 0117).

## Changed 22 December 2026: our own look at what is deployed is not a use

Four of the tools calculate as their page opens, and after every deploy each page is opened at two widths
(`web/site/tests/live.mjs`): eight uses nobody made. The look now sends `X-Weft-Tool-Source: live-look` in place of the
page's `web-widget`. The control plane answers it as it answers anyone, so a tool that is down is still seen, and counts
nothing. Keeping the look's questions from the control plane would have hidden that. Whoever else sends the word is not
counted either, which costs us a number and them nothing; the limit of requests per address holds for it too.
