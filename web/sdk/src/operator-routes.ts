// Generated from weft_contracts::OPERATIONS: do not edit. After changing an operation, run
// `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).

import type { Method } from "./operations.ts";

/** What only the operator's token may do: no browser's session is ever allowed it. */
export type OperatorOperationId = "abuse.list" | "abuse.takedown" | "abuse.restore" | "abuse.dismiss" | "agents.rollout" | "agents.halt" | "secret_key.status";

/** What is refused to every browser's session: a token's alone. */
export type TokenOperationId = "env.pull" | "runs.create" | "members.add" | "servers.install_script" | "tokens.create";

/** The routes of what only the operator's token may do: no browser's session is ever allowed it, so no page sends it. */
export const OPERATOR_ROUTES: { readonly [Id in OperatorOperationId]: readonly [Method, string, ...string[]] } = {
  "abuse.list": ["GET", "/v1/abuse"],
  "abuse.takedown": ["POST", "/v1/abuse/takedowns/{project}", "reason"],
  "abuse.restore": ["DELETE", "/v1/abuse/takedowns/{project}"],
  "abuse.dismiss": ["POST", "/v1/abuse/reports/{report}/dismiss"],
  "agents.rollout": ["GET", "/v1/agents/rollout"],
  "agents.halt": ["POST", "/v1/agents/rollout/halt"],
  "secret_key.status": ["GET", "/v1/secret-key"],
};

/** The routes of what is refused to every browser's session, so no page sends it. */
export const TOKEN_ROUTES: { readonly [Id in TokenOperationId]: readonly [Method, string, ...string[]] } = {
  "env.pull": ["GET", "/v1/projects/{name}/env/values/{environment}"],
  "runs.create": ["POST", "/v1/projects/{name}/runs", "command", "deployment?"],
  "members.add": ["POST", "/v1/members", "login"],
  "servers.install_script": ["GET", "/v1/servers/{id}/install-script"],
  "tokens.create": ["POST", "/v1/tokens", "name", "project", "reach?", "days?"],
};
