//! The agent rollout (decision 0069): where it stands, and its kill switch. Both are the operator's, with the
//! control plane's own token, because a rollout spans every team's servers. Listed in `OPERATIONS`.

use crate::effect::Effect;
use crate::operations::{Guard, Method, Operation};

pub(crate) const ROLLOUT: Operation = Operation {
    id: "agents.rollout",
    guard: Guard::Operator,
    method: Method::Get,
    path: "/v1/agents/rollout",
    cli: &["agents", "rollout"],
    mcp_tool: "agent_rollout",
    title: "Show the agent rollout",
    effect: Effect::READS,
    summary: "Show the agent release servers are moving to: its stage, each server that took it and how it went, \
              and the servers that must be installed again to move",
    inputs: &[],
};

pub(crate) const HALT: Operation = Operation {
    id: "agents.halt",
    guard: Guard::Operator,
    method: Method::Post,
    path: "/v1/agents/rollout/halt",
    cli: &["agents", "halt"],
    mcp_tool: "halt_agent_rollout",
    title: "Halt the agent rollout",
    effect: Effect::OVERWRITES.outside(),
    summary: "The kill switch: no server takes the agent release from now on, and those that did go back to the \
              version they ran before",
    inputs: &[],
};
