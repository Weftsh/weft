// `/llms.txt` (llmstxt.org): what Weft is, pricing, where its docs are, and keyless tool APIs, as Markdown.
import type { APIRoute } from "astro";
import { SITE, STARTER_DOCS } from "../content";
import { marketplaceWords } from "../content-marketplace";
import { catalog } from "../data/marketplace";
import { toolsSections } from "../tools/llms-tools.ts";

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

- [Quick start](${SITE.url}/docs/quick-start.md): from nothing to a first app live, on the hosted Weft or on a server of your own
- [The Weft guide](${SITE.url}/docs/guide.md): everything Weft does for the people using it, with the commands that do it
- [Self-hosting](${SITE.url}/docs/self-hosting.md): running the whole platform, control plane included, on servers of your own
- [Working on Weft as an agent](${SITE.url}/docs/agents.md): the deploy, read, fix, redeploy and test loop, and what else an agent may be asked
- [Reference](${SITE.url}/docs/reference.md): every command and MCP tool, with its HTTP route, inputs and the token it needs
- [platform.json schema](${SITE.url}/schema/platform.json): every key Weft's own deploy file takes, as JSON Schema

## Optional

- [Nx monorepo starter](${SITE.url}/starter): ${STARTER_DOCS.body}
- [Moving from Vercel](${SITE.url}/move-from-vercel): what carries over from a Vercel project, and what to do about what does not
- [Server hygiene & patch status](${SITE.url}/server-hygiene): eight checks on a server you own (updates, unattended-upgrades, reboot-required, SSH, firewall, how full its disk is, TLS expiry, Weft version drift); it reads and reports, and changes nothing: you own your server's security
- [Pricing](${SITE.url}/pricing): self-hosting is free; what the hosted control plane costs
- [Privacy](${SITE.url}/privacy): what weft.sh and the hosted Weft keep about people, for how long, and who else handles it; a self-hosted Weft sends us nothing
- [Terms](${SITE.url}/terms): what somebody agrees to who uses the hosted Weft: what stays theirs, what they may not do, paying, cancelling and refunds; a self-hosted Weft has the software's license instead
- [Support](${SITE.url}/support): where to write for help, a bug, a harmful app or a security problem, and what to send
- [Marketplace](${SITE.url}/marketplace): ${marketplaceWords(catalog.apps).forAgents} ${SITE.url}/marketplace/<slug>
- [Tools](${SITE.url}/tools): keyless calculators and JSON APIs for people and agents
- [Deployed with Weft badge](${SITE.url}/badge.svg): static SVG for READMEs (\`${SITE.url}/tools/badge\`)
- Tools with a page and no API, which work in a person's browser and send nothing they are given anywhere: [Railway, Render or Heroku against your own server](${SITE.url}/tools/paas-bill-calculator), [compose file to projects](${SITE.url}/tools/compose-to-weft), [check a .env file](${SITE.url}/tools/env-linter), [read a cron schedule](${SITE.url}/tools/cron-healthcheck)

## Keyless tool APIs

Stateless JSON endpoints on ${SITE.url}, served by Weft's control plane and proxied by Caddy (not static
files). No API key. CORS enabled (\`Access-Control-Allow-Origin: *\`). IP rate-limited (about 30 requests /
minute / address). Send \`X-Weft-Tool-Source: web-widget\` from the site widgets, or omit it (defaults to
\`agent-api\`) for direct agent/script callers. PostHog events tag \`source\` and a truncated \`user_agent\`
(never the caller's domain or Dockerfile contents).

${toolsSections()}
`,
    { headers: { "content-type": "text/plain; charset=utf-8" } },
  );
