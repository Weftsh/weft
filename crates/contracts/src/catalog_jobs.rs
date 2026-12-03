//! Background jobs' operations (decision 0057), listed in `OPERATIONS`.

use crate::operations::{Guard, Input, Method, Operation};

const PROJECT: Input = Input { name: "name", summary: "The project's name", required: true, flag: false };

pub(crate) const ENQUEUE: Operation = Operation {
    id: "jobs.enqueue",
    guard: Guard::Jobs,
    method: Method::Post,
    path: "/v1/projects/{name}/jobs",
    cli: &["jobs", "enqueue"],
    mcp_tool: "enqueue_job",
    summary: "Queue a background job: a payload POSTed to a path of the project's production once it is due, and \
              again after a backoff until the app answers 2xx",
    inputs: &[
        PROJECT,
        Input {
            name: "path",
            summary: "Where in the app it is POSTed, from `/`: /api/email",
            required: true,
            flag: false,
        },
        Input {
            name: "payload",
            summary: "The body it is sent with, at most 64 KiB: JSON is sent as application/json [default: none]",
            required: false,
            flag: false,
        },
        Input {
            name: "delay",
            summary: "Seconds before its first delivery, at most 2592000 (30 days) [default: 0]",
            required: false,
            flag: false,
        },
        Input {
            name: "attempts",
            summary: "How many times at most it is delivered, 1 to 10 [default: 5]",
            required: false,
            flag: false,
        },
    ],
};

pub(crate) const LIST: Operation = Operation {
    id: "jobs.list",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/jobs",
    cli: &["jobs", "list"],
    mcp_tool: "list_jobs",
    summary: "A project's latest background jobs: where each stands, its attempts, when it is next due and how its \
              last delivery went (never its payload)",
    inputs: &[PROJECT],
};
