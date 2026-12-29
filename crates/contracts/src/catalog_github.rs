//! Weft's GitHub App's operations (decision 0045).

use crate::effect::Effect;
use crate::operations::{Guard, Method, Operation};

pub(crate) const REPOSITORIES: Operation = Operation {
    id: "github.repositories",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/github/repositories",
    cli: &["github", "repos"],
    mcp_tool: "list_github_repositories",
    title: "List GitHub repositories",
    effect: Effect::READS.outside(),
    summary: "The repositories Weft's GitHub App reads for the team, private ones included, and the link to install \
              it on more",
    inputs: &[],
};
