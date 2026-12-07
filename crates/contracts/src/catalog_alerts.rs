//! Alerts by email (decision 0100), listed in `OPERATIONS`: the addresses a team's alerts are mailed to, each
//! confirmed by a link mailed to it; named and removed by people and the operator, never by an agent.

use crate::operations::{Guard, Input, Method, Operation};

pub(crate) const LIST: Operation = Operation {
    id: "alerts.list",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/alerts",
    cli: &["alerts"],
    mcp_tool: "list_alert_addresses",
    summary: "List the addresses the team's alerts are mailed to, each confirmed or waiting for someone to open the link mailed to it",
    inputs: &[],
};

pub(crate) const ADD: Operation = Operation {
    id: "alerts.add",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/alerts",
    cli: &["alerts", "add"],
    mcp_tool: "add_alert_address",
    summary: "Mail the team's alerts (a server offline or back, production down or back up, the servers limit near, a takedown) to an address, once someone opens the link mailed to it and confirms",
    inputs: &[Input {
        name: "address",
        summary: "The email address, such as ops@example.com",
        required: true,
        flag: false,
    }],
};

pub(crate) const REMOVE: Operation = Operation {
    id: "alerts.remove",
    guard: Guard::Team,
    method: Method::Delete,
    path: "/v1/alerts/{address}",
    cli: &["alerts", "remove"],
    mcp_tool: "remove_alert_address",
    summary: "Stop mailing the team's alerts to an address, at once",
    inputs: &[Input {
        name: "address",
        summary: "The email address, from `weft alerts`",
        required: true,
        flag: false,
    }],
};
