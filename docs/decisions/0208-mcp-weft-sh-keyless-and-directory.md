# 0208: `mcp.weft.sh` serves keyless tools and Host-aware OAuth beside `/v1/mcp`

Date: 2026-12-21. Status: accepted.

## Question

MCP at `/v1/mcp` (decision 0161) already mirrors every Weft operation behind OAuth 2.1 or a bearer token. Directory
reviewers and agent platforms also want a public MCP URL with **unauthenticated** calculators (VPS sizing, Vercel cost
comparison, `vercel.json` check, Next.js Dockerfile, domain readiness), clear **tool annotations**, and a stable host
(`mcp.weft.sh`) separate from the dashboard. How do we expose that without duplicating the control plane or weakening
auth for management tools?

## Decision

- **One control plane, one `/v1/mcp`.** `https://mcp.weft.sh` is a Caddy TLS name that reverse-proxies the same
  `weft-control-plane` as `app.weft.sh`. Set `WEFT_MCP_URL=https://mcp.weft.sh` so OAuth resource metadata and Origin
  checks accept that host. There is no second MCP binary.
- **Surface by credential.** Without a bearer token, `tools/list` offers only the keyless tools in
  `weft_contracts::keyless_mcp`. With a valid token (OAuth personal token, agent token, or operator token), the list
  is keyless tools plus every contract operation. `weft mcp` (stdio) stays operations-only.
- **Keyless calls POST `/api/tools/*` in process**, with `X-Weft-Tool-Source: mcp-keyless` so PostHog tags
  `source: "mcp-keyless"`. The same routes already serve weft.sh widgets (`web-widget`) and direct agent HTTP
  (`agent-api`). IP rate limits apply as before. New keyless routes: `/api/tools/vps-size`,
  `/api/tools/nextjs-dockerfile`, `/api/tools/domain-check` (stateless domain advice; no live DNS).
- **Management tools still require a bearer.** Calling an operation tool without a token answers `401` with
  `WWW-Authenticate` pointing at Host-aware `/.well-known/oauth-protected-resource/v1/mcp`, so OAuth discovery still
  works. Cookies are never accepted on `/v1/mcp`.
- **Tool annotations** (`readOnlyHint`, `destructiveHint`, `idempotentHint`, `openWorldHint`) are attached to every
  tool from `weft_contracts::mcp_annotations`: keyless tools are read-only and closed-world; GETs are read-only;
  deletes/rollbacks are destructive; writes that reach servers, GitHub, DNS, Stripe, or deploys are open-world.
  Annotations are hints for clients and directory reviewers, never a security boundary.
- **Discovery.** `GET /.well-known/mcp.json` names the Streamable HTTP URL, health (`/healthz`), OAuth well-knowns,
  license (`FSL-1.1-ALv2`), and keyless tool names. Directory submission copy lives in
  `docs/mcp-directory-submissions.md`.
- **Language.** Weft is **open-code / source-available under FSL-1.1-ALv2**. Never call it OSI “open-source” in MCP
  metadata, directory packs, or tool output.

## Consequences

- Directory submissions (Grok Marketplace, Muse Connector Platform, official MCP registry, Smithery, Glama, Cursor)
  can point at `https://mcp.weft.sh/v1/mcp` with a single health check and clear read vs write classification.
- Self-hosters leave `WEFT_MCP_URL` unset and keep using `WEFT_PUBLIC_URL/v1/mcp` only.
- Adding a keyless tool means one `/api/tools/*` handler (rate-limited, PostHog-tagged) and one row in
  `KEYLESS_TOOLS`; authenticated surface grows automatically.
