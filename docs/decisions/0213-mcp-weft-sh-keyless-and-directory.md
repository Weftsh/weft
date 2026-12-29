# 0213: `mcp.weft.sh` serves keyless tools beside authenticated `/v1/mcp`

Date: 2026-12-21. Status: accepted.

## Question

MCP at `/v1/mcp` (decision 0161) already mirrors every Weft operation behind OAuth 2.1 or a bearer token, with
**401 on connect** so clients discover OAuth via `WWW-Authenticate`. Directory reviewers also want
**unauthenticated** calculators (VPS sizing, Vercel cost comparison, `vercel.json` check, Next.js Dockerfile,
domain readiness), clear **tool annotations**, and a stable host (`mcp.weft.sh`). How do we expose that without
duplicating the control plane or breaking OAuth 2.1 discovery?

## Decision

- **One control plane, two MCP paths.** `https://mcp.weft.sh` is a Caddy TLS name that reverse-proxies the same
  `weft-control-plane` as `app.weft.sh`. Set `WEFT_MCP_URL=https://mcp.weft.sh` so OAuth resource metadata and Origin
  checks accept that host. There is no second MCP binary.
  *Changed 22 December 2026:* the hosted server never had that setting, so `mcp.weft.sh` called itself `app.weft.sh` and
  every client that checks what it is told (RFC 9728, section 3.3) refused to sign in there. The deploy now brings it
  (`.github/deploy/control-plane.public.env`, public settings alone, which the service reads last), and the live check puts
  back a deploy after which an MCP client could not sign in at either name.
  *Changed 21 December 2026:* the name passes on only what an MCP client asks for: `/v1/mcp`, `/v1/mcp/keyless`,
  `/.well-known/*` and `/healthz`. It passed on everything, so it was a second front door to the whole API, the agents'
  calls and the dashboard. Signing in happens at `app.weft.sh`, which the metadata names. `cargo xtask check` holds every
  public name in the Caddyfile to the paths listed for it (`xtask/src/security/public_hosts.rs`).
- **`/v1/mcp` stays strict (decision 0161).** Without a valid bearer, every request—including `initialize` and
  `tools/list`—answers `401` with `WWW-Authenticate` pointing at Host-aware
  `/.well-known/oauth-protected-resource/v1/mcp`. With a token, the surface lists every contract operation
  (with MCP ToolAnnotations). Cookies are never accepted.
- **`/v1/mcp/keyless` is the public calculator surface.** No token. `tools/list` offers only
  `weft_contracts::keyless_mcp`. Calling a management tool on this path still answers `401` with the same
  resource metadata (before input validation), so a mistaken client is steered to OAuth. `weft mcp` (stdio)
  stays operations-only.
  *Changed 21 December 2026:* a message there is at most 80 KB, what its largest tool takes and what names it, and each
  address may send 300 a minute, counted before the message is read. A body of 2 MB was kept and read for whoever sent
  it, and `initialize`, `tools/list` and a tool that does not exist were never counted. No route keeps a large body for
  somebody it does not know, but the two webhooks, whose signature is over all of it: each is sent 1 MB
  (`bins/control-plane/src/http/open_bodies_tests.rs`).
  *Changed 21 December 2026:* what a tool answers is passed on up to 1 MB and past that said to be too large. A tool's
  refusal is passed on in its own words, field by field, as `(invalid_input)`, and its rate limit as `(rate_limited)` with
  the seconds to wait; both came as one line saying the tool answered 400, or as `(internal)`. More than a tool takes is
  `(invalid_input)` too, with how much that is.
- **Keyless calls POST `/api/tools/*` in process**, with `X-Weft-Tool-Source: mcp-keyless` so PostHog tags `source:
  "mcp-keyless"`, and carry whose request it is so each caller keeps its own rate: decided where the call comes in,
  from its connection or a proxy the operator named (`WEFT_TRUSTED_PROXIES`), and handed on as a value of the
  program's own, never as `x-forwarded-for`, which anyone may send (changed 21 December 2026, decision 0211). New
  keyless routes: `/api/tools/vps-size`, `/api/tools/nextjs-dockerfile`, `/api/tools/domain-check`.
- **Typed keyless inputs.** Each keyless argument declares `string` / `number` / `boolean` / `json` in the MCP
  schema; bodies are built from that type (string fields never become numbers; numbers may parse numeric
  strings). Keyless tool argument names match the `/api/tools/*` handlers (e.g. `node_major`, `productions`).
- **Tool annotations** (`readOnlyHint`, `destructiveHint`, `idempotentHint`, `openWorldHint`) come from
  `weft_contracts::mcp_annotations`. Hints for clients and directory reviewers, never a security boundary.
  *Changed 21 December 2026:* they came from an operation's HTTP method and from words in its name, so `pull_env` said it only
  read, `run_command` and `set_env` did not say they were destructive, and every write said that repeating it was safe. Each
  operation now says what it does (`Operation::effect`: reads, answers a link, hands out a secret, adds, lets somebody in, or
  overwrites; whether it happens again each time; whether it reaches outside Weft), a field none can leave out, and the hints
  are read off it. `destructiveHint` is true for all that cannot be taken back, not only for what replaces or removes: a new
  member or token does what it likes before it is taken out, and a secret once out stays out (`pull_env`, which also leaves
  `readOnlyHint` off, since a client may run what only reads without asking). `crates/contracts/mcp-tools.md` lists every tool's,
  held by a test, and `web/sdk` carries what each operation does, for the buttons the dashboard leaves to a person (0042).
  *Changed 29 December 2026:* each tool has a title too, which the Claude Connectors Directory asks for and a client shows a
  person in place of the name. It is written by hand beside the name (`Operation::title`, `KeylessTool::title`), a field none
  can leave out, and never made from the name: `pull_env` is "Pull environment variables". `tools/list` says it as `title` and,
  for older clients, as `annotations.title`; a test holds each to words of its own, 50 characters at most.
- **Text others wrote** (added 21 December 2026). An agent reads a tool's answer as it reads its user, and a line of a log, a
  commit's message or a report of abuse is written by whoever sent it. An operation whose answer holds such text says so
  (`Effect::strangers`, held to each answer's schema by a test); its answer then has a second part saying that it is data, after
  the answer and never before it, so what parses the first part still does. `initialize` says it once for all the tools, with
  the links whose answers Weft cannot put anything beside (`get_whole_log`, `get_full_metrics`), and the agent skill says it
  before its first step. It lowers the odds and stops nothing: what an agent may do is its token's (decision 0030).
- **Discovery.** `GET /.well-known/mcp.json` names the authenticated URL, `keyless_url`, Host-aware `health`,
  OAuth well-knowns, license (`FSL-1.1-ALv2`), and keyless tool names. Directory copy:
  `docs/mcp-directory-submissions.md`.
- **Language.** Describe Weft as open code / source-available under `FSL-1.1-ALv2`, never as an OSI-approved license.

## Consequences

- Directory submissions can point at `https://mcp.weft.sh/v1/mcp` (auth) and `https://mcp.weft.sh/v1/mcp/keyless`
  (keyless) with one health check and clear read vs write classification.
- Self-hosters leave `WEFT_MCP_URL` unset and use `WEFT_PUBLIC_URL` paths only.
- Adding a keyless tool means one `/api/tools/*` handler and one row in `KEYLESS_TOOLS`.

## Changed 22 December 2026: the calculators have a page each

Three of the keyless tools name a page that a chat with MCP Apps can show their answer on, and the endpoint serves those
pages and Weft's skills to a client of the newest revision (decision 0238). It still needs no token and changes nothing.
