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
| Transport | MCP Streamable HTTP (JSON POST, no SSE session), revisions 2025-03-26, 2025-06-18, 2025-11-25 and 2026-07-28 ([decision 0238](decisions/0238-mcp-newest-revision.md)) |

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
4. For token-only reviewers: `weft tokens create --name directory-review` (the dashboard's Team > Tokens writes the command) and send `Authorization: Bearer wft_…` to `https://mcp.weft.sh/v1/mcp`. Prefer an **agent token scoped to one project** for write tests.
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
- [ ] A title and the four hints (`readOnlyHint`, etc.) present on every tool
- [ ] License stated as FSL-1.1-ALv2 / source-available / open code (never an OSI-approved license)
- [ ] Privacy / data-processing questionnaire completed (below)
- [ ] Persona business verification documents prepared (legal name, domain `weft.sh`, contact)

### Persona / business verification prep

| Item | Notes |
| --- | --- |
| Legal / brand name | Weft / Weft Deploy |
| Domain | weft.sh, mcp.weft.sh, app.weft.sh |
| Public repo | https://github.com/Weftsh/weft |
| Support contact | support@weft.sh, https://weft.sh/support |
| DPA / terms | https://weft.sh/terms for the hosted control plane; self-host keeps data on the operator’s servers |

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

Every tool with its title and its four hints, to paste whole: [`crates/contracts/mcp-tools.md`](../crates/contracts/mcp-tools.md). It is made
from what each operation says of itself (`Operation::title`, `Operation::effect`), the same as the live `title` and annotations on
`tools/list`, and a test holds it to them.

| What a tool does | Hints | Examples |
| --- | --- | --- |
| Only reads | `readOnlyHint: true` | `whoami`, `list_projects`, `get_logs`, `list_servers`, and the five keyless tools |
| Changes nothing, and answers a link good for a while | `readOnlyHint: false`, `destructiveHint: false` | `blob_url`, `get_whole_log`, `get_full_metrics` |
| Changes nothing, and hands out a secret, which is out for good | `readOnlyHint: false`, `destructiveHint: true` | `pull_env`, `get_install_script`, `export_env` |
| Adds, and takes nothing away | `readOnlyHint: false`, `destructiveHint: false` | `deploy`, `create_project`, `add_domain`, `create_server` |
| Lets somebody in | `destructiveHint: true` | `add_member`, `create_token`, `create_share_link`, `connect_server` |
| Replaces or takes away what is there | `destructiveHint: true` | `set_env`, `run_command`, `promote_deployment`, `rollback`, `rotate_app_key`, `update_project`, `connect_storage`, every `delete_`, `remove_` and `revoke_` tool |

- `idempotentHint: true` means that asking the same again changes nothing more. A tool that does its work again each time (`deploy`,
  `run_command`, `create_server`, `create_token`, `enqueue_job`, `set_env`, which deploys again) says `false`. Sent with the same
  `idempotency_key` a write happens once all the same, whatever its hint.
- `openWorldHint: true` marks what reaches outside Weft (GitHub, a cloud account, a server, Stripe) and what brings back words
  somebody outside the team can write: an app's logs, its busiest routes, a report of abuse.
- Annotations are **hints for UX and review**, not authorization.

---

## OpenAI (ChatGPT)

Submit as OpenAI's [submission page](https://developers.openai.com/plugins/deploy/submission) says; read its
[guidelines](https://developers.openai.com/plugins/plugin-guidelines) first.

| Field | Paste |
| --- | --- |
| MCP server URL | `https://mcp.weft.sh/v1/mcp` |
| Auth | OAuth 2.1: authorization code with PKCE (S256), a public client that registers itself. The person signs in to Weft with GitHub, in their browser. |
| Redirect | `https://chatgpt.com/connector_platform_oauth_redirect`, and no other: ChatGPT uses it for a server whose answers carry `iss` (RFC 9207), as Weft's do. `/connector/oauth/{callback_id}` is refused. |
| Scope of its token | `read`, for 90 days or until it is revoked |
| One-liner | Read your Weft projects, deployments, build logs, logs, metrics and uptime from ChatGPT. |

- **What it can do**: `whoami`, `list_projects`, `get_project`, `list_deployments`, `get_build_log`, `get_logs`, `get_metrics` and
  `get_uptime`, of every project of the person's team or of those they tick.
- **What it cannot, whoever lets it in**: deploy or change anything, start a checkout or open billing, read or set a variable,
  make a token. Those tools are not in its `tools/list`, and a call is refused. Do not paste the long description above,
  which tells of them.
- It is let in to nothing but that, so a reviewer needs only a team with a project that has been deployed.

**Try this first**, with two ChatGPT accounts and a Weft team made for it: nobody has seen yet that ChatGPT takes a code only
in the browser that asked for it (decision 0241).

1. In one browser, signed in to the first ChatGPT account, start adding Weft. Stop at Weft's page and copy its whole address.
2. Open that address in another browser, signed in to the second ChatGPT account and to Weft, and press Allow.
3. ChatGPT must refuse to connect, in both. Do it once more with the other browser signed in to no ChatGPT account.

Write what it did in decision 0241. If the first account can read the team, revoke the token in the team's token list, take
ChatGPT's entry out of `WEB_REDIRECTS` (`crates/domain/src/oauth_redirect.rs`), and submit nothing.

---

## Official MCP registry

Weft is there as `sh.weft/weft`, a name that belongs to whoever holds the key in `weft.sh`'s TXT record (`v=MCPv1`). Its
entry is `server.json` at the root of this repository: change the text, the address or the icon there. Every release
publishes it with the release's own version (the job `mcp-registry` in `.github/workflows/release.yml`,
[decision 2119](decisions/2119-a-release-names-itself-on-the-mcp-registry.md)); a rehearsal and a prerelease do not. A
version that is out is never changed, so a change to the file shows with the next release.

What it holds now: `curl 'https://registry.modelcontextprotocol.io/v0.1/servers?search=sh.weft/weft'`.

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

1. DNS: `mcp.weft.sh` → same edge as `app.weft.sh` (the front door's names in `.github/deploy/nginx/https-names.map` and
   `http-names.conf`, without which nginx does not pass it on, and the Caddy block in `.github/deploy/Caddyfile`, which passes
   on MCP, discovery and health alone; any other path answers 404).
2. Control plane env: `WEFT_MCP_URL=https://mcp.weft.sh` and `WEFT_PUBLIC_URL=https://app.weft.sh`.
3. Verify: `curl -fsS https://mcp.weft.sh/healthz`, `curl -fsS https://mcp.weft.sh/.well-known/mcp.json` (health Host-aware), POST `/v1/mcp` `initialize` without `Authorization` → 401 + `WWW-Authenticate`, POST `/v1/mcp/keyless` `tools/call` `vercel_savings` without token → 200.
