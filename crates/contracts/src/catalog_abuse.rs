//! Reports of abuse and takedowns (decision 0089): the operator's, with the control plane's own token, because they
//! span every team. Listed in `OPERATIONS`. The report itself is made outside the contract, at `/report`, by anyone.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

const PROJECT: Input = Input {
    name: "project",
    summary: "The project: its address, its team and name (`team_acme/shop`), its id, or its name while one team \
              alone has it",
    required: true,
    flag: false,
};

pub(crate) const LIST: Operation = Operation {
    id: "abuse.list",
    guard: Guard::Operator,
    method: Method::Get,
    path: "/v1/abuse",
    cli: &["abuse"],
    mcp_tool: "list_abuse",
    title: "List abuse reports and takedowns",
    effect: Effect::READS.strangers(),
    summary: "Show the reports of abuse waiting to be read, of every team, and the projects taken down, with why",
    inputs: &[],
};

pub(crate) const TAKEDOWN: Operation = Operation {
    id: "abuse.takedown",
    guard: Guard::Operator,
    method: Method::Post,
    path: "/v1/abuse/takedowns/{project}",
    cli: &["abuse", "takedown"],
    mcp_tool: "take_down_project",
    title: "Take down a project",
    effect: Effect::OVERWRITES,
    summary: "Take a project down: its names leave DNS and its servers stop serving and running it within a \
              minute, deploys are refused, its open reports close, and its team is shown why",
    inputs: &[
        PROJECT,
        Input {
            name: "reason",
            summary: "Why, in words its team is shown: \"Phishing for a bank's customers\"",
            required: true,
            flag: false,
        },
    ],
};

pub(crate) const RESTORE: Operation = Operation {
    id: "abuse.restore",
    guard: Guard::Operator,
    method: Method::Delete,
    path: "/v1/abuse/takedowns/{project}",
    cli: &["abuse", "restore"],
    mcp_tool: "restore_project",
    title: "Restore a project that was taken down",
    effect: Effect::ADDS,
    summary: "Put a project taken down back: its names and routes return, and the reputation check leaves it alone \
              from then",
    inputs: &[PROJECT],
};

pub(crate) const DISMISS: Operation = Operation {
    id: "abuse.dismiss",
    guard: Guard::Operator,
    method: Method::Post,
    path: "/v1/abuse/reports/{report}/dismiss",
    cli: &["abuse", "dismiss"],
    mcp_tool: "dismiss_report",
    title: "Dismiss an abuse report",
    effect: Effect::OVERWRITES,
    summary: "Close a report of abuse with nothing done: the app was not what it said",
    inputs: &[Input {
        name: "report",
        summary: "The report's id, from `weft abuse`",
        required: true,
        flag: false,
    }],
};
