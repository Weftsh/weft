//! What an MCP client a person let in to read alone may ask (decision 0241). It is a list, so that an operation is out
//! until somebody puts it in: a new one that reads is refused such a client until it is named here, and a test asks of
//! every read in the contract that it is either here or said there to be left out, and why.

use crate::Operation;

/// The operations a client that only reads may call: what a project is, what it deployed, and how it runs. Nothing that
/// changes anything, nothing that hands out a link others can use, and nothing that says a variable's name, who may open
/// an app, or whose addresses it refuses.
const READS: &[&str] = &[
    "auth.whoami",
    "projects.list",
    "projects.get",
    "deployments.list",
    "deployments.logs",
    "logs.get",
    "metrics.get",
    "uptime.get",
];

/// Whether a client that only reads may call `op`.
#[must_use]
pub fn reads(op: &Operation) -> bool {
    READS.contains(&op.id)
}

/// What it is told of any other.
pub const ONLY_READS: &str = "this client was let in to read projects, deployments, logs and metrics, and nothing else: \
     its person does the rest themselves, on the dashboard or with `weft`";

/// And of a project it was not let read, whether or not there is one of that name.
pub const NOT_CHOSEN: &str = "this client was let in to read some projects of the team's, and there is none of that name \
     among them: `list_projects` lists them";

#[cfg(test)]
#[path = "read_only_tests.rs"]
mod tests;
