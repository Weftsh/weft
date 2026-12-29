//! Tokens for agents (decision 0030), listed in `OPERATIONS`: made, listed and revoked by people and the
//! operator, never by an agent.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

pub(crate) const CREATE: Operation = Operation {
    id: "tokens.create",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/tokens",
    cli: &["tokens", "create"],
    mcp_tool: "create_token",
    title: "Create an agent token",
    effect: Effect::OPENS.every_time(),
    summary: "Make a token for an agent that reaches one project's previews, or its production too, for some days; shown once",
    inputs: &[
        Input {
            name: "name",
            summary: "What the agent is called, such as claude",
            required: true,
            flag: false,
        },
        Input { name: "project", summary: "The one project it reaches", required: true, flag: false },
        Input {
            name: "reach",
            summary: "previews (the default) or production",
            required: false,
            flag: false,
        },
        Input {
            name: "days",
            summary: "How many days it works for (default 30, at most 365)",
            required: false,
            flag: false,
        },
    ],
};

pub(crate) const LIST: Operation = Operation {
    id: "tokens.list",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/tokens",
    cli: &["tokens", "list"],
    mcp_tool: "list_tokens",
    title: "List tokens",
    effect: Effect::READS,
    summary: "List the team's tokens: whose each is, what it reaches and when it stops, never the token",
    inputs: &[],
};

pub(crate) const REVOKE: Operation = Operation {
    id: "tokens.revoke",
    guard: Guard::Team,
    method: Method::Delete,
    path: "/v1/tokens/{id}",
    cli: &["tokens", "revoke"],
    mcp_tool: "revoke_token",
    title: "Revoke a token",
    effect: Effect::OVERWRITES,
    summary: "Stop a token on its next request",
    inputs: &[Input {
        name: "id",
        summary: "The token's id, from `weft tokens list`",
        required: true,
        flag: false,
    }],
};
