//! Background jobs' operations (decision 0057), and those on production's own key that queues them (decision 0187),
//! listed in `OPERATIONS`.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

const PROJECT: Input = Input { name: "name", summary: "The project's name", required: true, flag: false };

pub(crate) const ENQUEUE: Operation = Operation {
    id: "jobs.enqueue",
    guard: Guard::Jobs,
    method: Method::Post,
    path: "/v1/projects/{name}/jobs",
    cli: &["jobs", "enqueue"],
    mcp_tool: "enqueue_job",
    title: "Queue a background job",
    effect: Effect::ADDS.every_time().outside(),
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
    title: "List background jobs",
    effect: Effect::READS,
    summary: "A project's latest background jobs: where each stands, its attempts, when it is next due and how its \
              last delivery went (never its payload)",
    inputs: &[PROJECT],
};

pub(crate) const APP_KEY_GET: Operation = Operation {
    id: "app_key.get",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/app-key",
    cli: &["app-key", "show"],
    mcp_tool: "get_app_key",
    title: "Show the status of a production key",
    effect: Effect::READS,
    summary: "How a project's production key (WEFT_TOKEN) stands: when it was last rotated, by whom, and whether \
              production holds the key now in use (never the key itself)",
    inputs: &[PROJECT],
};

pub(crate) const APP_KEY_ROTATE: Operation = Operation {
    id: "app_key.rotate",
    guard: Guard::Production,
    method: Method::Post,
    path: "/v1/projects/{name}/app-key/rotate",
    cli: &["app-key", "rotate"],
    mcp_tool: "rotate_app_key",
    title: "Rotate a production key",
    effect: Effect::OVERWRITES.every_time().outside(),
    summary: "Rotate a project's production key (WEFT_TOKEN) when it leaked: the old key is refused from this answer \
              on, and production is deployed again so its app is given the new one; jobs already queued are still \
              delivered",
    inputs: &[PROJECT],
};
