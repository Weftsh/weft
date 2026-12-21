// `/llms.txt` (llmstxt.org): what Weft is, pricing, where its docs are, and keyless tool APIs, as Markdown.
import type { APIRoute } from "astro";
import { SITE } from "../content";
import { REQUEST_SCHEMA_HINT as SAVINGS_SCHEMA } from "../tools/vercel-savings/schema.ts";
import { REQUEST_SCHEMA_HINT as VERCEL_JSON_SCHEMA } from "../tools/vercel-json-check/schema.ts";

const schemaJson = JSON.stringify(SAVINGS_SCHEMA, null, 2);
const vercelJsonSchemaJson = JSON.stringify(VERCEL_JSON_SCHEMA, null, 2);

export const GET: APIRoute = () =>
  new Response(
    `# Weft Deploy

> Vercel simplicity on your own servers: any Linux box over SSH, storage in your own S3. Sign in with GitHub,
> connect a server, pick a repo, get a URL; every branch gets a protected preview, and idle apps freeze so
> one server holds many. Open code: source-available under the FSL-1.1-ALv2, free to self-host.

Everything Weft does is one operation offered three ways: an HTTP API, the \`weft\` command line and an MCP
server (\`weft mcp\`). A coding agent deploys a branch, reads its logs, fixes it, redeploys and tests the
preview with a bypass token, using a token that reaches one project's previews.

## Pricing

- Self-host: free (you run the control plane).
- Hosted control plane: **$5/month** includes **2 servers**; **$3/month** for each extra server.
- Your cloud (DigitalOcean, Hetzner, Vultr, or any SSH box) bills compute at its own list price. Weft never
  marks up servers. The default DigitalOcean size Weft makes is \`s-2vcpu-4gb\` ($24/mo at list price).

Human-readable pricing: ${SITE.url}/pricing

## Docs

- [The Weft guide](${SITE.url}/docs/guide.md): everything Weft does for the people using it, with the commands that do it
- [Self-hosting](${SITE.url}/docs/self-hosting.md): running the whole platform, control plane included, on servers of your own
- [Working on Weft as an agent](${SITE.url}/docs/agents.md): the deploy, read, fix, redeploy and test loop, and what else an agent may be asked
- [Reference](${SITE.url}/docs/reference.md): every command and MCP tool, with its HTTP route, inputs and the token it needs
- [platform.json schema](${SITE.url}/schema/platform.json): every key Weft's own deploy file takes, as JSON Schema

## Optional

- [Moving from Vercel](${SITE.url}/move-from-vercel): what carries over from a Vercel project, and what to do about what does not
- [Pricing](${SITE.url}/pricing): self-hosting is free; what the hosted control plane costs
- [Tools](${SITE.url}/tools): keyless calculators and JSON APIs for people and agents

## Keyless tool APIs

Stateless JSON endpoints on ${SITE.url}, served by Weft's control plane and proxied by Caddy (not static
files). No API key. CORS enabled (\`Access-Control-Allow-Origin: *\`). IP rate-limited (about 30 requests /
minute / address). Send \`X-Weft-Tool-Source: web-widget\` from the site widgets, or omit it (defaults to
\`agent-api\`) for direct agent/script callers.

### POST ${SITE.url}/api/tools/vercel-savings

Compare a month of Vercel Pro usage to Weft hosted + DigitalOcean droplets at cost.

UI: ${SITE.url}/tools/vercel-calculator

#### Request JSON schema

\`\`\`json
${schemaJson}
\`\`\`

#### Example request

\`\`\`http
POST /api/tools/vercel-savings HTTP/1.1
Host: weft.sh
Content-Type: application/json
X-Weft-Tool-Source: agent-api

{
  "team_seats": 3,
  "monthly_bandwidth_gb": 200,
  "function_gb_hours": 40,
  "function_invocations": 2000000,
  "image_optimizations": 8000,
  "build_minutes": 120
}
\`\`\`

#### Example response (shape)

\`\`\`json
{
  "input": { "team_seats": 3, "monthly_bandwidth_gb": 200, "function_gb_hours": 40, "function_invocations": 2000000, "image_optimizations": 8000, "build_minutes": 120 },
  "vercel": { "total_usd": 60.0, "seats_usd": 60, "bandwidth_usd": 0, "compute_usd": 0, "images_usd": 0, "builds_usd": 0, "usage_credit_applied_usd": 1.23, "lines": [] },
  "weft": {
    "total_usd": 29.0,
    "platform_usd": 5,
    "servers": 1,
    "droplet": { "slug": "s-2vcpu-4gb", "count": 1, "unit_usd": 24, "total_usd": 24, "rationale": "…" },
    "lines": []
  },
  "savings": { "monthly_usd": 31.0, "annual_usd": 372.0, "percent": 51.67 },
  "source": "agent-api",
  "rates_note": "…"
}
\`\`\`

Validation errors are HTTP 400 with \`error\`, optional \`fields\`, and the same \`schema\` object.
Rate limits are HTTP 429 with \`Retry-After\`.

### POST ${SITE.url}/api/tools/vercel-json-check

Classify a \`vercel.json\` against Weft's real deploy key map: supported features, mapped features (with Weft
equivalents such as autoscaling for \`regions\` / function memory), warnings, and unsupported keys, plus an
overall grade (\`A\`–\`F\`) and summary. Stateless and keyless. When the document uses unsupported keys, Weft
records an anonymized PostHog event whose \`unsupported_paths\` property lists **only** those key/feature
paths (never env values, domains, URLs, or PII), tagged with \`source\` and \`user_agent\`.

UI: ${SITE.url}/tools/vercel-json-check

#### Request JSON schema

\`\`\`json
${vercelJsonSchemaJson}
\`\`\`

#### Example request

\`\`\`http
POST /api/tools/vercel-json-check HTTP/1.1
Host: weft.sh
Content-Type: application/json
X-Weft-Tool-Source: agent-api

{
  "vercel_json": {
    "rewrites": [{ "source": "/(.*)", "destination": "/index.html" }],
    "regions": ["iad1"],
    "kv": { "store": "sessions" }
  }
}
\`\`\`

A bare \`vercel.json\` object as the body (without the \`vercel_json\` wrapper) is also accepted.

#### Example response (shape)

\`\`\`json
{
  "supported": [{ "path": "rewrites", "message": "applied as Vercel documents it" }],
  "mapped": [{
    "path": "regions",
    "message": "ignored: autoscaling decides placement",
    "weft": "Autoscaling places apps; there is no regions pin"
  }],
  "warnings": [],
  "unsupported": [{ "path": "kv", "message": "not supported by Weft; ignored" }],
  "fatal": null,
  "grade": "C",
  "summary": "Mostly compatible; some keys Weft ignores (1 supported, 1 mapped to Weft equivalents, 1 unsupported).",
  "counts": { "supported": 1, "mapped": 1, "warnings": 0, "unsupported": 1 },
  "source": "agent-api"
}
\`\`\`

Validation errors are HTTP 400 with \`error\`, optional \`fields\`, and the same \`schema\` object.
Rate limits are HTTP 429 with \`Retry-After\`.

<!-- Future tools (WEF-64, …): append another ### POST section under Keyless tool APIs. -->
`,
    { headers: { "content-type": "text/plain; charset=utf-8" } },
  );
