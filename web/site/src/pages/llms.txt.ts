// `/llms.txt` (llmstxt.org): what Weft is and where its docs are, as Markdown, for language models.
import type { APIRoute } from "astro";
import { SITE } from "../content";

export const GET: APIRoute = () =>
  new Response(
    `# Weft Deploy

> Vercel simplicity on your own servers: any Linux box over SSH, storage in your own S3. Sign in with GitHub,
> connect a server, pick a repo, get a URL; every branch gets a protected preview, and idle apps freeze so
> one server holds many. Open code: source-available under the FSL-1.1-ALv2, free to self-host.

Everything Weft does is one operation offered three ways: an HTTP API, the \`weft\` command line and an MCP
server (\`weft mcp\`). A coding agent deploys a branch, reads its logs, fixes it, redeploys and tests the
preview with a bypass token, using a token that reaches one project's previews.

## Docs

- [The Weft guide](${SITE.url}/docs/guide.md): everything Weft does for the people using it, with the commands that do it
- [Self-hosting](${SITE.url}/docs/self-hosting.md): running the whole platform, control plane included, on servers of your own
- [Working on Weft as an agent](${SITE.url}/docs/agents.md): the deploy, read, fix, redeploy and test loop, and what else an agent may be asked
- [Reference](${SITE.url}/docs/reference.md): every command and MCP tool, with its HTTP route, inputs and the token it needs
- [platform.json schema](${SITE.url}/schema/platform.json): every key Weft's own deploy file takes, as JSON Schema

## Optional

- [Moving from Vercel](${SITE.url}/move-from-vercel): what carries over from a Vercel project, and what to do about what does not
- [Pricing](${SITE.url}/pricing): self-hosting is free; what the hosted control plane costs
`,
    { headers: { "content-type": "text/plain; charset=utf-8" } },
  );
