//! Who a token is, and the team's members by GitHub login (decision 0013), listed in `OPERATIONS`.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

const LOGIN: Input =
    Input { name: "login", summary: "A GitHub login, such as octocat", required: true, flag: false };

pub(crate) const WHOAMI: Operation = Operation {
    id: "auth.whoami",
    guard: Guard::Anyone,
    method: Method::Get,
    path: "/v1/me",
    cli: &["whoami"],
    mcp_tool: "whoami",
    title: "Show who is signed in",
    effect: Effect::READS,
    summary: "Say who the API takes you to be: a member's GitHub login, or the operator's token",
    inputs: &[],
};

pub(crate) const ADD: Operation = Operation {
    id: "members.add",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/members",
    cli: &["members", "add"],
    mcp_tool: "add_member",
    title: "Add a team member",
    effect: Effect::OPENS,
    summary: "Add someone to the team by GitHub login: they can sign in, use the API and open previews",
    inputs: &[LOGIN],
};

pub(crate) const LIST: Operation = Operation {
    id: "members.list",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/members",
    cli: &["members", "list"],
    mcp_tool: "list_members",
    title: "List team members",
    effect: Effect::READS,
    summary: "List the team's members",
    inputs: &[],
};

pub(crate) const REMOVE: Operation = Operation {
    id: "members.remove",
    guard: Guard::Team,
    method: Method::Delete,
    path: "/v1/members/{login}",
    cli: &["members", "remove"],
    mcp_tool: "remove_member",
    title: "Remove a team member",
    effect: Effect::OVERWRITES,
    summary: "Remove someone from the team: their tokens and sessions stop on their next request",
    inputs: &[LOGIN],
};
