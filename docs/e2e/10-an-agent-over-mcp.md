# 10. An agent over MCP

Make a token (`weft tokens create --name claude --project shop`) and drive `weft mcp` with it, as a coding agent
does: `deploy` a branch with an `idempotency_key`, the same call again (same deployment), `list_deployments`
until ready, `get_logs`; `deploy` of production, `rollback` and another project's `list_env` are refused, and
`weft activity` names the agent token.

## Last run

- Date: 2026-12-02
- Flow: An agent over MCP with a previews-only token: deploy, retry with the same key, read, refused production
- Result: Pass
