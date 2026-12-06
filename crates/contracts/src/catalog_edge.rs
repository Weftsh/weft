//! Edge mode's operations (decision 0086): one address for every app of a team, on two of its servers in a connected
//! cloud account, listed in `OPERATIONS`.

use crate::operations::{Guard, Input, Method, Operation};

pub(crate) const SHOW: Operation = Operation {
    id: "edge.show",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/edge",
    cli: &["edge"],
    mcp_tool: "show_edge",
    summary: "Show edge mode: the one address every app of the team answers at, and the servers that hold it",
    inputs: &[],
};

pub(crate) const ENABLE: Operation = Operation {
    id: "edge.enable",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/edge",
    cli: &["edge", "enable"],
    mcp_tool: "enable_edge",
    summary: "Turn edge mode on: an address the cloud moves between two of the team's servers there, which every \
              app answers at, and which survives either server",
    inputs: &[Input {
        name: "cloud",
        summary: "The connected account whose servers hold it: digitalocean, hetzner or vultr",
        required: true,
        flag: false,
    }],
};

pub(crate) const DISABLE: Operation = Operation {
    id: "edge.disable",
    guard: Guard::Team,
    method: Method::Delete,
    path: "/v1/edge",
    cli: &["edge", "disable"],
    mcp_tool: "disable_edge",
    summary: "Turn edge mode off: every app answers at its own server's address again, and the address is given \
              back two minutes later",
    inputs: &[],
};
