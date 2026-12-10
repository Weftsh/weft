// Generated from weft_contracts::OPERATIONS: do not edit. After changing an operation, run
// `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).

import type { Method, OperatorOperationId } from "./operations.ts";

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
