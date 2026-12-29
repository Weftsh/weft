//! What a project's processes printed (decision 0008), all of it that its servers keep (decision 0085), each
//! build's output (decision 0053), what its apps did by the minute (decision 0054), and whether its production
//! answers (decision 0055).

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

const PROJECT: Input = Input { name: "name", summary: "The project's name", required: true, flag: false };

pub(crate) const STREAM: Operation = Operation {
    id: "logs.get",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/logs",
    cli: &["logs"],
    mcp_tool: "get_logs",
    title: "Read app logs",
    effect: Effect::READS.strangers(),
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

pub(crate) const WHOLE: Operation = Operation {
    id: "logs.whole",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/logs/whole",
    cli: &["logs", "--whole"],
    mcp_tool: "get_whole_log",
    title: "Get links to the whole log",
    effect: Effect::LINKS.outside(),
    summary: "Read every line a project's processes printed that its servers still keep (14 days and 256 MB on each), \
              with secrets redacted: a link to each server that routes one of its apps, read from that server's \
              router, good for five minutes; `weft logs --whole` reads them all and merges their lines by time",
    inputs: &[PROJECT],
};

pub(crate) const BUILD: Operation = Operation {
    id: "deployments.logs",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/deployments/{id}/logs",
    cli: &["deployments", "logs"],
    mcp_tool: "get_build_log",
    title: "Read a build log",
    effect: Effect::READS.strangers(),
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

pub(crate) const METRICS: Operation = Operation {
    id: "metrics.get",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/metrics",
    cli: &["metrics"],
    mcp_tool: "get_metrics",
    title: "Read app metrics",
    effect: Effect::READS,
    summary: "Read what a project's apps did by the minute: requests by how they were answered, p50 and p95 \
              latency, bytes sent, CPU and memory, summed across its deployments and servers, kept for a day",
    inputs: &[
        PROJECT,
        Input {
            name: "deployment",
            summary: "Only this deployment's minutes (its id)",
            required: false,
            flag: false,
        },
        Input {
            name: "minutes",
            summary: "How many minutes back, the one in progress included (default 60, at most 1440)",
            required: false,
            flag: false,
        },
    ],
};

pub(crate) const FULL_METRICS: Operation = Operation {
    id: "metrics.full",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/metrics/full",
    cli: &["metrics", "--full"],
    mcp_tool: "get_full_metrics",
    title: "Get links to the full metrics",
    effect: Effect::LINKS.outside(),
    summary: "Read a project's full metrics, which its servers keep for 14 days: requests, latency and bytes by \
              the minute, the busiest routes and the slowest requests; a link to each server that routes one of its \
              apps, read from that server's router (add `&minutes=N`, at most 20160), good for five minutes; \
              `weft metrics --full` reads them all and adds them up",
    inputs: &[PROJECT],
};

pub(crate) const UPTIME: Operation = Operation {
    id: "uptime.get",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/uptime",
    cli: &["uptime"],
    mcp_tool: "get_uptime",
    title: "Read production uptime",
    effect: Effect::READS,
    summary: "Read whether a project's production is up and since when, as Weft's checks from outside find it \
              once a minute: the share of the last day's checks it answered, its outages of the last 30 days and \
              the last hour's checks",
    inputs: &[PROJECT],
};
