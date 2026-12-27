// Markdown sections for keyless tool APIs in /llms.txt (keeps llms.txt.ts under the line limit).

import { REQUEST_SCHEMA_HINT as SAVINGS_SCHEMA } from "./vercel-savings/schema.ts";
import { REQUEST_SCHEMA_HINT as VERCEL_JSON_SCHEMA } from "./vercel-json-check/schema.ts";
import { REQUEST_SCHEMA_HINT as VPS_SCHEMA } from "./vps-size/schema.ts";
import { REQUEST_SCHEMA_HINT as DOMAIN_SCHEMA } from "./domain-check/schema.ts";
import { REQUEST_SCHEMA_HINT as DOCKERFILE_SCHEMA } from "./nextjs-dockerfile/schema.ts";

const site = "https://weft.sh";

/** `note` is what a reader has to know of the example beyond its words, each line ended. */
function block(title: string, ui: string, schema: unknown, exampleReq: string, exampleRes: string, note = ""): string {
  return `### POST ${site}${title}

UI: ${site}${ui}

#### Request JSON schema

\`\`\`json
${JSON.stringify(schema, null, 2)}
\`\`\`

#### Example request

\`\`\`http
${exampleReq}
\`\`\`

#### Example response (shape)

\`\`\`json
${exampleRes}
\`\`\`

${note}Validation errors are HTTP 400 with \`error\`, optional \`fields\`, and the same \`schema\` object.
Rate limits are HTTP 429 with \`Retry-After\`.
`;
}

/** Every keyless `/api/tools/*` section agents read from llms.txt. */
export function toolsSections(): string {
  return [
    block(
      "/api/tools/vercel-savings",
      "/tools/vercel-calculator",
      SAVINGS_SCHEMA,
      `POST /api/tools/vercel-savings HTTP/1.1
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
}`,
      `{
  "vercel": { "total_usd": 60.0 },
  "weft": { "total_usd": 29.0, "droplet": { "slug": "s-2vcpu-4gb", "count": 1 } },
  "savings": { "monthly_usd": 31.0, "annual_usd": 372.0, "percent": 51.67 },
  "source": "agent-api"
}`,
    ),
    `### POST ${site}/api/tools/vercel-json-check

Classify a \`vercel.json\` against Weft's real deploy key map: supported features, mapped features (with Weft
equivalents such as autoscaling for \`regions\` / function memory), warnings, and unsupported keys, plus an
overall grade (\`A\`–\`F\`) and summary. Stateless and keyless. When the document uses unsupported keys, Weft
records an anonymized PostHog event whose \`unsupported_paths\` property lists **only** the names of
those settings, a \`functions\` pattern as \`*\` (never env values, file names, domains, URLs, or PII), tagged with
\`source\` and \`user_agent\`.

UI: ${site}/tools/vercel-json-check

#### Request JSON schema

\`\`\`json
${JSON.stringify(VERCEL_JSON_SCHEMA, null, 2)}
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

#### Example response (shape)

\`\`\`json
{
  "supported": [{ "path": "rewrites" }],
  "mapped": [{ "path": "regions" }],
  "unsupported": [{ "path": "kv" }],
  "grade": "C",
  "source": "agent-api"
}
\`\`\`

Validation errors are HTTP 400 with \`error\`, optional \`fields\`, and the same \`schema\` object.
Rate limits are HTTP 429 with \`Retry-After\`.
`,
    block(
      "/api/tools/vps-size",
      "/tools/vps-size",
      VPS_SCHEMA,
      `POST /api/tools/vps-size HTTP/1.1
Host: weft.sh
Content-Type: application/json
X-Weft-Tool-Source: agent-api

{
  "framework": "next",
  "productions": 2,
  "previews": 3,
  "monthly_bandwidth_gb": 100,
  "database": "managed-postgres"
}`,
      `{
  "droplet": { "slug": "s-2vcpu-4gb", "count": 1, "unit_usd": 24 },
  "weft": { "servers": 1, "platform_usd": 5 },
  "database": { "kind": "managed-postgres", "unit_usd": 15 },
  "total_usd": 44,
  "stack": { "title": "Next.js ×2 on Weft", "lines": [] },
  "source": "agent-api"
}`,
    ),
    block(
      "/api/tools/domain-check",
      "/tools/domain-check",
      DOMAIN_SCHEMA,
      `POST /api/tools/domain-check HTTP/1.1
Host: weft.sh
Content-Type: application/json
X-Weft-Tool-Source: agent-api

{ "domain": "www.shop.example.com" }`,
      `{
  "domain": "www.shop.example.com",
  "apex": false,
  "recommended": {
    "dns": { "type": "CNAME", "name": "www.shop", "value": "<project>-<scope>.weft.cx" },
    "caa": [{ "tag": "issue", "value": "letsencrypt.org" }]
  },
  "looked_up": false,
  "source": "agent-api"
}`,
      `The value ends in the control plane's \`WEFT_PLATFORM_DOMAIN\`, which is \`weft.cx\` on the hosted Weft. A control plane
that publishes no names in DNS answers an A record to \`<server-public-ip>\` instead.

`,
    ),
    block(
      "/api/tools/nextjs-dockerfile",
      "/tools/nextjs-dockerfile",
      DOCKERFILE_SCHEMA,
      `POST /api/tools/nextjs-dockerfile HTTP/1.1
Host: weft.sh
Content-Type: application/json
X-Weft-Tool-Source: agent-api

{ "package_manager": "pnpm", "node_major": 22 }`,
      `{
  "dockerfile": "FROM node:22-alpine AS deps\\n…",
  "next_config_snippet": "module.exports = { output: 'standalone' }",
  "notes": ["A Dockerfile in the project root makes this an image app…"],
  "source": "agent-api"
}`,
    ),
  ].join("\n");
}
