//! What a project's processes printed (decision 0008), and each build's output (decision 0053).

use crate::operations::{Guard, Input, Method, Operation};

const PROJECT: Input = Input { name: "name", summary: "The project's name", required: true, flag: false };

pub(crate) const STREAM: Operation = Operation {
    id: "logs.get",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/logs",
    cli: &["logs"],
    mcp_tool: "get_logs",
    summary: "Read what a project's processes printed, every process in one stream, with secrets redacted",
    inputs: &[
        PROJECT,
        Input {
            name: "after",
            summary: "Only lines after this one (a `seq`, or `next` from the last read), to follow the stream",
            required: false,
            flag: false,
        },
        Input {
            name: "lines",
            summary: "How many lines at most (default 100, at most 1000)",
            required: false,
            flag: false,
        },
    ],
};

pub(crate) const BUILD: Operation = Operation {
    id: "deployments.logs",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/deployments/{id}/logs",
    cli: &["deployments", "logs"],
    mcp_tool: "get_build_log",
    summary: "Read what a deployment's build printed, with secrets redacted: the newest 2,000 lines of each of a \
              project's 50 newest builds",
    inputs: &[
        PROJECT,
        Input { name: "id", summary: "The deployment's id", required: true, flag: false },
        Input {
            name: "after",
            summary: "Only lines after this one (a `seq`, or `next` from the last read), to follow the build",
            required: false,
            flag: false,
        },
        Input {
            name: "lines",
            summary: "How many lines at most: the newest, or the first after `after` (default and at most 2000)",
            required: false,
            flag: false,
        },
    ],
};
