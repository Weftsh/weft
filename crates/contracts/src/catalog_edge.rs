//! Edge mode's operations (decision 0086): one permanent address for every app of a team in a connected cloud
//! account, starting with one online production server and adding automatic failover standby when a second joins,
//! listed in `OPERATIONS`.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

pub(crate) const SHOW: Operation = Operation {
    id: "edge.show",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/edge",
    cli: &["edge"],
    mcp_tool: "show_edge",
    title: "Show edge mode",
    effect: Effect::READS,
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
    title: "Turn on edge mode",
    effect: Effect::ADDS.outside(),
    summary: "Turn edge mode on: one permanent address every app answers at, held by an online production server \
              in the cloud account with automatic failover standby once a second joins",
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
    title: "Turn off edge mode",
    effect: Effect::OVERWRITES.outside(),
    summary: "Turn edge mode off: every app answers at its own server's address again, and the address is given \
              back two minutes after Weft's names have left it, for the provider to give to another customer. Answers \
              each custom domain whose A record may still be the address, with the record to make in its place",
    inputs: &[],
};
