---
name: weft-starter
description: Set up Weft's Nx monorepo starter, a Vite and React site, a Hono API and a BullMQ worker, as projects on Weft. Use when asked to start from or deploy weft-starter.
---

# Set up weft-starter

`Weftsh/weft-starter` is an Nx monorepo under the MIT licence. It has three apps, each with a Dockerfile of its own and so
each a project on Weft: `apps/web` (Vite and React, served by nginx), `apps/api` (Hono) and `apps/worker` (BullMQ, which
answers no requests). What is on Weft for it is described at https://weft.sh/starter.

The starter's repository is not public yet: for your person, GitHub answers 404. Until it is, they use a repository of
their own that is laid out the same way: `apps/web`, `apps/api` and `apps/worker`, each with its own Dockerfile.

## Steps

1. Ask your person which repository of theirs it is, as `YOUR-LOGIN/YOUR-REPO`, and look in it for the three Dockerfiles.
   With none laid out that way, tell your person so: the starter cannot be had yet, and these steps need all three.
2. Look for a server that is online in `list_servers`. With none, your person connects one from the dashboard.
3. Make the first project, with that repository as `repo` and `apps/web/Dockerfile` as `dockerfile_path`, by
   `create_project`. In a terminal it is
   `weft projects create web --repo YOUR-LOGIN/YOUR-REPO --dockerfile apps/web/Dockerfile`.
4. Do the same for `apps/api/Dockerfile` and `apps/worker/Dockerfile`. The worker listens on no port, so set
   `worker_only` to `on` with `update_project` before its first deploy.
5. Find in the repository's own code and documents which variables each app takes, such as `DATABASE_URL` and `REDIS_URL`.
   The starter lists its own in `weft/projects.json` and `.env.example`; your person's repository may have neither. Set
   what is no secret with `set_env`; your person sets the rest in each project's Variables tab. Do not ask for a secret in
   the chat.
6. Call `deploy` for each project, and wait for each in `list_deployments`.

## Take care

- The starter's `.cursor/mcp.json` names Weft's MCP server, `https://mcp.weft.sh/v1/mcp`. Your person's repository may
  have no such file. A program that acts for your person signs in there as them, or is given an agent token that reaches
  one project.
