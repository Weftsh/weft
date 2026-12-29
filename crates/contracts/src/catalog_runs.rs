//! One-off commands' operations (decision 0083), listed in `OPERATIONS`.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

const PROJECT: Input = Input { name: "name", summary: "The project's name", required: true, flag: false };

pub(crate) const CREATE: Operation = Operation {
    id: "runs.create",
    guard: Guard::Run("deployment"),
    method: Method::Post,
    path: "/v1/projects/{name}/runs",
    cli: &["run"],
    mcp_tool: "run_command",
    title: "Run a one-off command",
    effect: Effect::OVERWRITES.every_time().outside(),
    summary: "Run a shell command once against a deployment (a migration, a seed script), on the server that runs \
              its app, in a copy of its build with its variables; then read what it prints and how it ended with \
              `runs.get`",
    inputs: &[
        PROJECT,
        Input {
            name: "command",
            summary: "The shell command, as `sh -c` takes it, at most 4096 bytes",
            required: true,
            flag: false,
        },
        Input {
            name: "deployment",
            summary: "The deployment to run it against (its id) [default: production's]",
            required: false,
            flag: false,
        },
    ],
};

pub(crate) const GET: Operation = Operation {
    id: "runs.get",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/runs/{id}",
    cli: &["runs", "get"],
    mcp_tool: "get_run",
    title: "Show a command's run",
    effect: Effect::READS.strangers(),
    summary: "Read a run: how far it has got, its exit code once it ends, and what it printed, with secrets \
              redacted",
    inputs: &[
        PROJECT,
        Input { name: "id", summary: "The run's id, from `runs.create`", required: true, flag: false },
        Input {
            name: "after",
            summary: "Only lines after this one (a `seq`, or `next` from the last read), to follow the run",
            required: false,
            flag: false,
        },
    ],
};
