//! A branch's preview's operation (decision 0258), listed in `OPERATIONS`.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

pub(crate) const REMOVE: Operation = Operation {
    id: "previews.remove",
    guard: Guard::Branch("branch"),
    method: Method::Post,
    path: "/v1/projects/{name}/previews/remove",
    cli: &["previews", "remove"],
    mcp_tool: "remove_preview",
    title: "Remove a preview",
    effect: Effect::OVERWRITES,
    summary: "Remove a branch's preview at once: its address stops answering and its app stops, until the branch is deployed again; what production serves or can be rolled back to stays",
    inputs: &[
        Input { name: "name", summary: "The project's name", required: true, flag: false },
        Input {
            name: "branch",
            summary: "The branch whose preview goes, never the production branch",
            required: true,
            flag: false,
        },
    ],
};
