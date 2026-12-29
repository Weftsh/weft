//! A team's private networks' operations (decision 0167), listed in `OPERATIONS`: a person's or the operator's,
//! never an agent token's, as they change what reaches what across the team's projects.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

const NETWORK: Input = Input { name: "network", summary: "The network's name", required: true, flag: false };

const PROJECT: Input = Input { name: "project", summary: "A project's name", required: true, flag: false };

pub(crate) const LIST: Operation = Operation {
    id: "networks.list",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/networks",
    cli: &["networks", "list"],
    mcp_tool: "list_networks",
    title: "List private networks",
    effect: Effect::READS,
    summary: "List the team's private networks and the projects each holds",
    inputs: &[],
};

pub(crate) const SHOW: Operation = Operation {
    id: "networks.show",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/networks/{network}",
    cli: &["networks", "show"],
    mcp_tool: "get_network",
    title: "Show a private network",
    effect: Effect::READS,
    summary: "The projects a private network holds, and what a preview with no partner of its branch reaches",
    inputs: &[NETWORK],
};

pub(crate) const CREATE: Operation = Operation {
    id: "networks.create",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/networks",
    cli: &["networks", "create"],
    mcp_tool: "create_network",
    title: "Create a private network",
    effect: Effect::ADDS,
    summary: "Make a private network: the projects it holds reach each other at http://<project>.internal, and \
              no other app reaches them that way",
    inputs: &[Input {
        name: "name",
        summary: "Lowercase letters, digits and hyphens, up to 30",
        required: true,
        flag: false,
    }],
};

pub(crate) const DELETE: Operation = Operation {
    id: "networks.delete",
    guard: Guard::Team,
    method: Method::Delete,
    path: "/v1/networks/{network}",
    cli: &["networks", "delete"],
    mcp_tool: "delete_network",
    title: "Delete a private network",
    effect: Effect::OVERWRITES,
    summary: "Delete a private network: its projects no longer reach each other through it",
    inputs: &[NETWORK],
};

pub(crate) const ADD: Operation = Operation {
    id: "networks.add",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/networks/{network}/projects",
    cli: &["networks", "add"],
    mcp_tool: "add_to_network",
    title: "Add a project to a private network",
    effect: Effect::OPENS,
    summary: "Put a project in a private network: it reaches the others there, and they reach it",
    inputs: &[NETWORK, PROJECT],
};

pub(crate) const REMOVE: Operation = Operation {
    id: "networks.remove",
    guard: Guard::Team,
    method: Method::Delete,
    path: "/v1/networks/{network}/projects/{project}",
    cli: &["networks", "remove"],
    mcp_tool: "remove_from_network",
    title: "Remove a project from a private network",
    effect: Effect::OVERWRITES,
    summary: "Take a project out of a private network: it and the others there no longer reach each other",
    inputs: &[NETWORK, PROJECT],
};

pub(crate) const PREVIEWS_REACH_PRODUCTION: Operation = Operation {
    id: "networks.previews_reach_production",
    guard: Guard::Team,
    method: Method::Put,
    path: "/v1/networks/{network}/previews-reach-production",
    cli: &["networks", "previews-reach-production"],
    mcp_tool: "let_previews_reach_production",
    title: "Set whether previews can reach production",
    effect: Effect::OVERWRITES,
    summary: "Let a preview whose branch another project lacks call that project's production (on), or refuse \
              it (off)",
    inputs: &[NETWORK, Input { name: "state", summary: "on or off", required: true, flag: false }],
};
