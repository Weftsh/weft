//! A folder's upload (decision 0096), listed in `OPERATIONS`.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

pub(crate) const CREATE: Operation = Operation {
    id: "uploads.create",
    guard: Guard::Upload,
    method: Method::Post,
    path: "/v1/projects/{name}/uploads",
    cli: &["uploads", "create"],
    mcp_tool: "create_upload",
    title: "Get a link to upload a folder to deploy",
    effect: Effect::ADDS.every_time(),
    summary: "Where to PUT a folder's packed archive (a gzipped tar of it under build/) to deploy it, for 15 minutes: \
              the team's own bucket, by a signed URL, or the control plane when the team has none. `weft deploy \
              --folder` packs, sends and deploys in one command",
    inputs: &[
        Input { name: "name", summary: "The project's name", required: true, flag: false },
        Input {
            name: "bytes",
            summary: "The archive's size in bytes, at most 104857600 (100 MB)",
            required: true,
            flag: false,
        },
        Input {
            name: "sha256",
            summary: "The archive's SHA-256, as 64 lowercase hex digits",
            required: true,
            flag: false,
        },
    ],
};
