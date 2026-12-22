---
name: weft-starter
description: Wire the Weft Nx monorepo starter (Weftsh/weft-starter) — three apps, marketplace env vars, GitHub Actions → Weft deploy, and MCP pre-wired to mcp.weft.sh.
---

# Wire weft-starter

The starter is MIT-licensed; Weft Deploy remains open-code / source-available under FSL-1.1-ALv2.

## What you get

- Vite + React web (nginx on 80/8080), Hono API, BullMQ `worker_only`
- Bounded packages and architecture gates
- Marketplace env var stubs
- `.cursor/mcp.json` pointed at `https://mcp.weft.sh`
- GitHub Actions workflow that deploys with Weft

## Steps

1. Clone `Weftsh/weft-starter` (or use it as the template).
2. `weft login`, then `create_project` for the starter repo.
3. Set marketplace-related env vars the apps expect (`list_env` / `set_env`); use URL elicitation for secrets.
4. Deploy `main` (or the production branch); confirm the three processes show on `list_servers` / project status.
5. For agents: give them a project-scoped token and keep MCP on `mcp.weft.sh`.

## Docs

- Marketing page: weft.sh/starter
- Agent skill reference on the control plane lists every operation beside its CLI form.
