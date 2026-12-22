---
name: deploy-to-weft
description: Deploy a GitHub repository to Weft end to end — create the project if needed, deploy a branch, wait for the build, read logs on failure, and test the preview with a bypass token.
---

# Deploy a repo to Weft

Weft deploys a GitHub repository to the team's own servers. Every branch gets a preview; production is the production branch (usually `main`).

## Steps

1. Confirm the person is signed in (`whoami`). Ask them for a project-scoped agent token if the current token is too narrow.
2. If the project does not exist yet: `create_project` with the GitHub `owner/repo`.
3. Deploy the branch you worked on: `deploy` with `name` and `branch`. It answers at once with the deployment `id` and `url`; the build runs on a server.
4. Poll `list_deployments` until that deployment's status is `ready` or `failed`. Builds often take a minute or more.
5. On failure: read `get_build_log` for the full build output, fix the repo, push or `deploy` again.
6. To test a preview without GitHub sign-in: `create_bypass_token` once, send `x-weft-protection-bypass` on requests (never commit the token).

## Notes

- Use `idempotency_key` on writes you may retry.
- Prefer `--dry-run` / `"dry_run": true` before an unsure change.
- Secrets: never invent env values; use URL elicitation or the dashboard for sensitive inputs.
