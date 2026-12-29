//! Environment variables: list, set, unset, pull, same-team copy, and encrypted export (decision 0200).

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

const PROJECT: Input = Input { name: "name", summary: "The project's name", required: true, flag: false };

const ENV_KEY: Input = Input {
    name: "key",
    summary: "The variable's name: letters, digits and `_`, such as DATABASE_URL",
    required: true,
    flag: false,
};

pub(crate) const DRY_RUN: Input = Input {
    name: "dry_run",
    summary: "Say what would happen, and change nothing",
    required: false,
    flag: true,
};

pub(crate) const NO_REDEPLOY: Input = Input {
    name: "no_redeploy",
    summary: "Change the variable only: what runs keeps its values until its next deploy",
    required: false,
    flag: true,
};

const ENVIRONMENT: Input =
    Input { name: "environment", summary: "production or preview", required: true, flag: false };

pub(crate) const LIST: Operation = Operation {
    id: "env.list",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/env",
    cli: &["env", "list"],
    mcp_tool: "list_env",
    title: "List environment variables",
    effect: Effect::READS,
    summary: "List a project's environment variables and the environments each is set for, never their values",
    inputs: &[PROJECT],
};

pub(crate) const SET: Operation = Operation {
    id: "env.set",
    guard: Guard::Environments("environments"),
    method: Method::Put,
    path: "/v1/projects/{name}/env/{key}",
    cli: &["env", "set"],
    mcp_tool: "set_env",
    title: "Set an environment variable",
    effect: Effect::OVERWRITES.every_time().outside(),
    summary: "Set an environment variable for production, previews or both, and deploy again what each runs",
    inputs: &[
        PROJECT,
        ENV_KEY,
        Input {
            name: "value",
            summary: "The value, kept encrypted; empty, each environment named keeps the one it has",
            required: true,
            flag: false,
        },
        Input {
            name: "environments",
            summary: "production, preview, or both comma-separated (default: both)",
            required: false,
            flag: false,
        },
        Input {
            name: "only",
            summary: "Take the value away from every environment not named",
            required: false,
            flag: true,
        },
        DRY_RUN,
        NO_REDEPLOY,
    ],
};

pub(crate) const UNSET: Operation = Operation {
    id: "env.unset",
    guard: Guard::Production,
    method: Method::Delete,
    path: "/v1/projects/{name}/env/{key}",
    cli: &["env", "unset"],
    mcp_tool: "unset_env",
    title: "Remove an environment variable",
    effect: Effect::OVERWRITES.outside(),
    summary: "Remove an environment variable from every environment, and deploy again what each runs",
    inputs: &[PROJECT, ENV_KEY, DRY_RUN, NO_REDEPLOY],
};

pub(crate) const PULL: Operation = Operation {
    id: "env.pull",
    guard: Guard::Environment("environment"),
    method: Method::Get,
    path: "/v1/projects/{name}/env/values/{environment}",
    cli: &["env", "pull"],
    mcp_tool: "pull_env",
    title: "Pull environment variables",
    effect: Effect::HANDS_OUT,
    summary: "Show every environment variable's value in one environment, as a .env file",
    inputs: &[PROJECT, ENVIRONMENT],
};

pub(crate) const COPY_FROM: Operation = Operation {
    id: "env.copy_from",
    guard: Guard::Environment("environment"),
    method: Method::Post,
    path: "/v1/projects/{name}/env/copy-from",
    cli: &["env", "copy-from"],
    mcp_tool: "copy_env_from",
    title: "Copy variables from another project",
    effect: Effect::OVERWRITES.every_time().outside(),
    summary: "Copy variables from another project on the same team, resealing server-side (never returns values)",
    inputs: &[
        PROJECT,
        Input {
            name: "from",
            summary: "The source project's name on this team",
            required: true,
            flag: false,
        },
        Input {
            name: "environment",
            summary: "production or preview: which environment to copy",
            required: true,
            flag: false,
        },
        Input {
            name: "keys",
            summary: "Names to copy, comma-separated; absent means every variable in that environment",
            required: false,
            flag: false,
        },
        Input {
            name: "overwrite",
            summary: "Replace names the target already has (default: false)",
            required: false,
            flag: true,
        },
        DRY_RUN,
        NO_REDEPLOY,
    ],
};

pub(crate) const EXPORT: Operation = Operation {
    id: "env.export",
    guard: Guard::Environment("environment"),
    method: Method::Post,
    path: "/v1/projects/{name}/env/export",
    cli: &["env", "export"],
    mcp_tool: "export_env",
    title: "Email encrypted environment variables",
    effect: Effect::HANDS_OUT.every_time().outside(),
    summary: "Email an encrypted .env for one environment; the HTTP answer is only the one-time key (never values or the blob)",
    inputs: &[PROJECT, ENVIRONMENT],
};
