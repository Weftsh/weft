---
name: weft-starter
description: Set up Weft's Nx monorepo starter, a Vite and React site, a Hono API and a BullMQ worker, as projects on Weft. Use when asked to start from or deploy weft-starter.
---

# Set up weft-starter

`Weftsh/weft-starter` is an Nx monorepo under the MIT licence. It has three apps, each with a Dockerfile of its own and so
each a project on Weft: `apps/web` (Vite and React, served by nginx), `apps/api` (Hono) and `apps/worker` (BullMQ, which
answers no requests). What is on Weft for it is described at https://weft.sh/starter.

## Steps

1. Your person forks the repository on GitHub, so that their projects deploy a copy they can change, and clones the fork.
2. Look for a server that is online in `list_servers`. With none, your person connects one from the dashboard.
3. Make the first project, with the fork as `repo` and `apps/web/Dockerfile` as `dockerfile_path`, by `create_project`. In
   a terminal it is `weft projects create weft-starter-web --repo YOUR-LOGIN/weft-starter --dockerfile apps/web/Dockerfile`.
4. Do the same for `apps/api/Dockerfile` and `apps/worker/Dockerfile`. The worker listens on no port, so set
   `worker_only` to `on` with `update_project` before its first deploy.
5. Read `weft/projects.json` and `.env.example` in the repository for the variables each app takes, such as
   `DATABASE_URL` and `REDIS_URL`. Set what is no secret with `set_env`; your person sets the rest in each project's
   Variables tab. Do not ask for a secret in the chat.
6. Call `deploy` for each project, and wait for each in `list_deployments`.

## Take care

- `.cursor/mcp.json` in the repository names Weft's MCP server, `https://mcp.weft.sh/v1/mcp`. A program that acts for your
  person signs in there as them, or is given an agent token that reaches one project.
