# AI-Agent Directory Submission Pack (`mcp.weft.sh`)

Ready-to-paste materials for listing Weft’s Streamable HTTP MCP server. Architecture: [decision 0213](decisions/0213-mcp-weft-sh-keyless-and-directory.md). Auth model: [decision 0161](decisions/0161-mcp-over-http.md).

**License language (required everywhere):** Weft Deploy is **open code / source-available under [FSL-1.1-ALv2](https://fsl.software/)**. Do **not** describe it as an OSI-approved license.

| Field | Value |
| --- | --- |
| Public MCP URL (authenticated) | `https://mcp.weft.sh/v1/mcp` |
| Keyless MCP URL | `https://mcp.weft.sh/v1/mcp/keyless` |
| Health | `GET https://mcp.weft.sh/healthz` → `ok` |
| Discovery | `GET https://mcp.weft.sh/.well-known/mcp.json` (includes `transport.keyless_url`) |
| OAuth protected resource | `GET https://mcp.weft.sh/.well-known/oauth-protected-resource/v1/mcp` |
| OAuth authorization server | `GET https://app.weft.sh/.well-known/oauth-authorization-server` (issuer is always `WEFT_PUBLIC_URL`) |
| Website | `https://weft.sh` |
| Docs | `https://weft.sh/docs` |
| Org / GitHub | `Weftsh` / `https://github.com/Weftsh/weft` |
| Logo | `https://weft.sh/favicon.svg` (1:1; also ship a 512×512 PNG for directories that require raster) |
| Transport | MCP Streamable HTTP (JSON POST, no SSE session) |

---

## Short description (≤ 160 characters)

Weft Deploy MCP: keyless VPS/Vercel/Dockerfile tools, plus OAuth-signed deploy, logs, env, domains, and rollback on your servers.

## Long description

Weft is a Vercel-simple app platform on servers you bring (any Linux box over SSH, storage in your own S3). This MCP server exposes:

1. **Keyless tools** at `/v1/mcp/keyless` (no account): Vercel cost comparison, `vercel.json` compatibility, VPS sizing, Next.js Dockerfile generation, and custom-domain readiness. Rate-limited per client IP; analytics tagged `source: mcp-keyless`.
2. **Authenticated tools** at `/v1/mcp` (OAuth 2.1 + PKCE, or a scoped API / agent token; **401 on connect** for OAuth discovery): every Weft API operation—deploy, logs, environment variables, domains, server/app status, rollback, and the rest of the contract—with MCP tool annotations so clients can tell read from write.

Code is source-available under FSL-1.1-ALv2 (not an OSI-approved license). The hosted control plane is at `app.weft.sh`; `mcp.weft.sh` is the same process behind a dedicated hostname.

## Categories / tags

`deploy`, `hosting`, `devops`, `vercel-alternative`, `self-host`, `mcp`, `oauth`, `nextjs`, `dockerfile`, `cost-calculator`

---

## Grok Bot / Cursor (Grok Build) / Grok Marketplace

Submit at [https://grok.com/marketplace/submit-a-plugin](https://grok.com/marketplace/submit-a-plugin) (see also [xai-org/plugin-marketplace](https://github.com/xai-org/plugin-marketplace)).

| Field | Paste |
| --- | --- |
| Org handle | `Weftsh` |
| Plugin / server name | `Weft` |
| Public MCP URL | `https://mcp.weft.sh/v1/mcp` |
| Logo | 1:1 square; use `web/site/public/favicon.svg` exported to PNG 512×512 if the form rejects SVG |
| One-liner | Short description above |
| Full description | Long description above |
| Auth | OAuth 2.1 (authorization code + PKCE, public client, loopback redirect). Also accepts `Authorization: Bearer` (personal or agent token). |
| Persistent test account | See **Test account** below |

### OAuth & persistent test-account setup

1. Create a Weft team on `https://app.weft.sh` with a GitHub user dedicated to directory review (e.g. `weft-mcp-reviewer`).
2. Connect at least one non-production server and one disposable project (or use keyless tools only for smoke).
3. For OAuth: register as a public MCP client against `https://app.weft.sh/oauth/register` with a loopback redirect (`http://127.0.0.1:<port>/callback`). Consent happens on `app.weft.sh`; tokens are 90-day personal tokens.
4. For token-only reviewers: `weft tokens create --name directory-review` (or dashboard Tokens) and send `Authorization: Bearer wft_…` to `https://mcp.weft.sh/v1/mcp`. Prefer an **agent token scoped to one project** for write tests.
5. Smoke: `POST /v1/mcp` `initialize` without token → 401 + `WWW-Authenticate`; `POST /v1/mcp/keyless` `tools/list` / `vercel_savings` without token → 200; `whoami` on `/v1/mcp` with token → 200.

---

## Meta Muse Connector Platform

- Portal: [https://platform.muse.ai/](https://platform.muse.ai/)
- Docs: [https://platform.muse.ai/docs](https://platform.muse.ai/docs)

### Existing MCP checklist

- [ ] Server URL: `https://mcp.weft.sh/v1/mcp` (Streamable HTTP; 401 without bearer)
- [ ] Keyless URL: `https://mcp.weft.sh/v1/mcp/keyless`
- [ ] Health: `https://mcp.weft.sh/healthz`
- [ ] Discovery JSON: `https://mcp.weft.sh/.well-known/mcp.json`
- [ ] OAuth metadata reachable (protected resource + authorization server)
- [ ] Keyless tools work without credentials on `/v1/mcp/keyless`
- [ ] Authenticated `/v1/mcp` refuses without bearer / complete OAuth (`initialize` included)
- [ ] Tool annotations present on every tool (`readOnlyHint`, etc.)
- [ ] License stated as FSL-1.1-ALv2 / source-available / open code (never an OSI-approved license)
- [ ] Privacy / data-processing questionnaire completed (below)
- [ ] Persona business verification documents prepared (legal name, domain `weft.sh`, contact)

### Persona / business verification prep

| Item | Notes |
| --- | --- |
| Legal / brand name | Weft / Weft Deploy |
| Domain | weft.sh, mcp.weft.sh, app.weft.sh |
| Public repo | https://github.com/Weftsh/weft |
| Support contact | Use the address listed on weft.sh / GitHub org |
| DPA / terms | Hosted control plane ToS on weft.sh; self-host keeps data on the operator’s servers |

### Data-processing questionnaire (suggested answers)

| Question | Answer |
| --- | --- |
| What data does the MCP process? | Keyless: calculator inputs only (no account). Authenticated: whatever the caller’s Weft token can already reach (projects, deploys, logs, env values when revealed, domains, servers). |
| Is data used to train models? | No. |
| Where is data stored? | Hosted: control-plane Postgres and the team’s own object storage. Self-host: operator’s database/bucket. Keyless tools are stateless (rate-limit memory only). |
| Cross-border transfer? | Hosted operator’s region; customer S3 may be in the customer’s region. |
| Retention | Per Weft product defaults (e.g. logs/metrics windows); keyless requests not retained as customer content. |
| Subprocessors | Hosting, DNS, email, analytics (PostHog when configured), Stripe when billing is on—as documented for the hosted product. |
| User deletion | Team/member removal and token revoke; contact support for hosted account closure. |

### Read / write classification (Muse)

Matches live MCP annotations from `weft_contracts::mcp_annotations` and `keyless_mcp`.

**Read-only (`readOnlyHint: true`, closed world):**

| Tool | Notes |
| --- | --- |
| `vercel_savings` | Keyless cost estimate |
| `vercel_json_check` | Keyless compatibility report |
| `vps_size` | Keyless droplet recommendation |
| `nextjs_dockerfile` | Keyless Dockerfile text |
| `domain_check` | Keyless DNS/HTTPS advice (no live probe) |
| Every contract tool whose HTTP method is `GET` | e.g. `whoami`, `list_projects`, `get_project`, `list_deployments`, `get_logs`, `list_env`, `list_domains`, `list_servers`, status/list reads |

**Writes, non-destructive (`readOnlyHint: false`, `destructiveHint: false`, usually `openWorldHint: true`):**

| Examples | Notes |
| --- | --- |
| `deploy` / `deployments.create` | Creates a deployment |
| `env.set` | Sets variables (idempotent retries) |
| `domains.add` / attach-style domain tools | Attaches a domain |
| `create_project`, server connect/install, cloud create | Additive platform changes |

**Destructive writes (`destructiveHint: true`):**

| Examples | Notes |
| --- | --- |
| `rollback` / `projects.rollback` | Restores a prior production |
| `delete` / `remove` / `revoke` / `destroy` / `unset` / `disconnect` / `halt` / take-down style ids | Removes or undoes |

All writes are marked `idempotentHint: true` because the API takes idempotency keys. Annotations are **hints for UX and review**, not authorization.

---

## Official MCP registry

Publish a server card pointing at:

```json
{
  "name": "io.github.Weftsh/weft",
  "description": "Weft Deploy MCP — keyless calculators and OAuth-managed deploys on your servers (FSL-1.1-ALv2).",
  "remotes": [{ "type": "streamable-http", "url": "https://mcp.weft.sh/v1/mcp" }]
}
```

Include homepage `https://weft.sh`, license `FSL-1.1-ALv2`, and OAuth instructions from decision 0161.

## Smithery

- Server URL (keyless scan / empty config): `https://mcp.weft.sh/v1/mcp/keyless`
- Authenticated URL: `https://mcp.weft.sh/v1/mcp` requires OAuth or `headers.Authorization` (unauthenticated
  `initialize` returns `401`).
- Config: empty for keyless on `/v1/mcp/keyless`; for authenticated use the client’s OAuth or a
  `headers.Authorization` bearer against `/v1/mcp`.
- README blurb: long description above; stress FSL / source-available.

## Glama

- Same MCP URL and health check.
- Categories: DevOps / Hosting.
- Screenshot: dashboard or `tools/list` in an MCP client; logo 1:1.

## Cursor / VS Code directory metadata

```json
{
  "mcpServers": {
    "weft": {
      "url": "https://mcp.weft.sh/v1/mcp"
    }
  }
}
```

For local stdio instead: `weft mcp` (operations only; no keyless tools). Cursor/VS Code OAuth follows the well-known protected-resource metadata on `mcp.weft.sh`.

---

## Operator checklist (hosted)

1. DNS: `mcp.weft.sh` → same edge as `app.weft.sh` (Caddy block in `.github/deploy/Caddyfile`, which passes on MCP, discovery and
   health alone; any other path answers 404).
2. Control plane env: `WEFT_MCP_URL=https://mcp.weft.sh` and `WEFT_PUBLIC_URL=https://app.weft.sh`.
3. Verify: `curl -fsS https://mcp.weft.sh/healthz`, `curl -fsS https://mcp.weft.sh/.well-known/mcp.json` (health Host-aware), POST `/v1/mcp` `initialize` without `Authorization` → 401 + `WWW-Authenticate`, POST `/v1/mcp/keyless` `tools/call` `vercel_savings` without token → 200.
