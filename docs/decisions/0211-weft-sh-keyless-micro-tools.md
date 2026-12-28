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
  or PII). Of a `vercel.json`'s unsupported keys only the settings' names go: a `functions` pattern is a `*`, and a name
  not spelled as Vercel spells a setting (letters alone, the first small) is left out, since it may be a file or a
  domain. The answer to the visitor names each key in full.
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
- **weft.sh keeps one rate for all of its visitors, as before, for now** (22 December 2026). For Caddy there to see who a
  visitor is, nginx's stream has to send it a PROXY header and Caddy has to read one without missing one that is not
  there: `fallback_policy`, which is Caddy 2.8's. weft.sh's is older: its deploys log `using provided configuration`,
  which 2.7.6 was the last to say, and 2.6.2 and 2.7.6 both refuse a Caddyfile with that block. It would have stopped
  every deploy, so it is not in the Caddyfile, and `cargo xtask check` refuses it there. `WEFT_TRUSTED_PROXIES` stays
  unset on that server until then: what Caddy says of a visitor is 127.0.0.1 for everyone.
- **What gives each its own there** is a change of its own, that brings Caddy 2.8 or later to weft.sh and adds the block
  in the same go. The block was run on 2.8.0, 2.8.4 and 2.11.9 behind a real nginx:
  `listener_wrappers { proxy_protocol { allow 127.0.0.1/32; fallback_policy skip }; tls }` (a line each), in `servers`.
  The order on the server is then that Caddyfile, `proxy_protocol on;` in the nginx `stream` server that passes to
  `127.0.0.1:4443`, and last `WEFT_TRUSTED_PROXIES=127.0.0.1` with a restart of `weft-control-plane`. nginx before Caddy
  takes the site down, as a Caddy without the block takes the header for a broken TLS handshake; the setting before nginx
  has a visitor's own header believed. Whatever else that `stream` server passes on has to read the header too.
- **A Caddyfile its Caddy does not take changes nothing.** `install.sh` validates it, then reloads Caddy before it swaps
  anything else: when the reload is refused, Caddy keeps what it runs, the file before it is put back and the deploy
  stops there (`xtask/src/deploy_scripts_tests.rs`).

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

## Changed 24 December 2026: the domain check follows the control plane's settings

It had the hosted Weft's domain written in, so another control plane sent people to `<project>-<scope>.weft.cx`, where
none of its apps answer. The CNAME now ends in `WEFT_PLATFORM_DOMAIN`, names at or under it or `WEFT_PREVIEWS_DOMAIN`
are refused (as `weft.sh` and `weft.page` are everywhere), and a control plane that publishes no names in DNS advises an
A record to the server that runs production, as `weft domains list` gives (decision 0064). It is advice only, as before:
it reads settings, and looks nothing up.

## Changed 25 December 2026: the checker refuses what a deploy refuses

It graded a file by its keys' names, so a cron schedule `daily` was "Fully compatible" and stopped the deploy. It now
reads a file as a deploy does: `services`, each key by the deploy's own reader, then the routes compiled as the router
compiles them. What a deploy stops at is `fatal`, in its words, and the grade is F.

- **Never a private value.** A condition's value that cannot be read is said without why, and a test Vercel does not
  name without its name: either may quote a host or a secret.
- **A limit on the work.** Compiling is slow for what anyone may post: 64 KB of `(\w{100})` took a minute. So the work is
  counted before a pattern is compiled, to half a second or so for a file, and on the tree the compiler itself reads:
  what the text says is too little for some patterns and too much for others (`route_work`, in the domain). The count
  is the same on every machine. It is the most a pattern can cost, never a list of what is known to be dear: in a class
  read in any case, only a few plain things are cheap, and all else counts as a look-up of every character.
  Past it the report warns that a deploy may still refuse a route, so such a file is never "Fully compatible".
- **Away from the server's own threads.** Two files are checked at once, for everyone together, each on a thread of its
  own. One that gets no turn within five seconds is answered 503 and asked to try again.
- **Held to a deploy** by a refused value for every supported key, and by the deploy files' fuzz target for any file.

## Changed 28 December 2026: a page draws only the answer to its newest question

Answers may come in another order than they were asked for, and the VPS sizing page then ended on a size its form no
longer named. A tool's page draws an answer, or a refusal, only while it is the answer to the newest question, and a
change to the form makes every answer still on its way an old one. `web/site/src/scripts/tool-answers.ts` asks, and
tells a page nothing of an answer that came too late. All five tools that ask the control plane ask through it, and a
Semgrep rule (`.semgrep/tool-asked-outside-its-module.yml`) refuses a `fetch` beside it in the site's scripts.
