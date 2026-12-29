//! Making a project and changing its settings: where it lives, its production branch (decision 0065), and when
//! its apps freeze (decision 0051), and how much memory they get (decision 0257).

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

const PROJECT: Input = Input { name: "name", summary: "The project's name", required: true, flag: false };

const ROOT_DIRECTORY: Input = Input {
    name: "root_directory",
    summary: "Where in the repository the project lives, such as web/site; empty for the repository's root",
    required: false,
    flag: false,
};

const PRODUCTION_BRANCH: Input = Input {
    name: "production_branch",
    summary: "The branch whose deploys go to production; every other branch deploys a preview [default: the \
              repository's default branch, when Weft's GitHub App reads it, else main]",
    required: false,
    flag: false,
};

const NEW_PRODUCTION_BRANCH: Input = Input {
    name: "production_branch",
    summary: "The branch whose deploys go to production from the next deploy; every other branch deploys a preview",
    required: false,
    flag: false,
};

const FREEZE_PREVIEWS: Input = Input {
    name: "freeze_previews",
    summary: "When its previews freeze once nobody opens them: idle minutes (1 to 10080), never, or default (the \
              platform's)",
    required: false,
    flag: false,
};

const FREEZE_PRODUCTION: Input = Input {
    name: "freeze_production",
    summary: "When production freezes once nobody opens it: idle minutes (1 to 10080), never, or default (never)",
    required: false,
    flag: false,
};

const MEMORY_PRODUCTION: Input = Input {
    name: "memory_production",
    summary: "How much memory each running instance of production gets, from its next deploy: whole megabytes (128 to \
              65536), or default (512). Next.js needs 256 or more",
    required: false,
    flag: false,
};

const MEMORY_PREVIEWS: Input = Input {
    name: "memory_previews",
    summary: "How much memory each running instance of a preview gets, from its next deploy: whole megabytes (128 to \
              65536), or default (256). Next.js needs 256 or more",
    required: false,
    flag: false,
};

const INSTALL_COMMAND: Input = Input {
    name: "install_command",
    summary: "The project's own install command, used where the repository's vercel.json sets none; \"\" clears it",
    required: false,
    flag: false,
};

const BUILD_COMMAND: Input = Input {
    name: "build_command",
    summary: "The project's own build command, used where the repository's vercel.json sets none; \"\" clears it",
    required: false,
    flag: false,
};

const OUTPUT_DIRECTORY: Input = Input {
    name: "output_directory",
    summary: "The project's own output directory, inside the project's, used where the repository's vercel.json sets \
              none; \"\" clears it",
    required: false,
    flag: false,
};

const DEV_COMMAND: Input = Input {
    name: "dev_command",
    summary: "The project's own development command for weft dev, used where the repository's vercel.json sets none; \
              \"\" clears it",
    required: false,
    flag: false,
};

const DOCKERFILE_PATH: Input = Input {
    name: "dockerfile_path",
    summary: "Relative Dockerfile path inside the project (such as ci_cd/Dockerfile), or `none` to skip root \
              Dockerfile detection and use native framework detection; \"\" clears it",
    required: false,
    flag: false,
};

const NODE_VERSION: Input = Input {
    name: "node_version",
    summary: "Node version for builds (20, 22.x, 22.14.0, lts/*); wins over engines.node, .nvmrc and \
              .node-version. Omit or \"\" / auto for auto-detect (repo pin, else Node 22 LTS)",
    required: false,
    flag: false,
};

const BRANCH_PREVIEWS: Input = Input {
    name: "branch_previews_enabled",
    summary: "Whether pushes and pull requests to non-production branches create preview deployments: on or off \
              (default on). Production branch pushes always deploy",
    required: false,
    flag: false,
};

const AUTO_DEPLOY: Input = Input {
    name: "auto_deploy",
    summary: "Whether GitHub pushes create deployments: on or off (default on). Manual deploys still build when off",
    required: false,
    flag: false,
};

const WORKER_ONLY: Input = Input {
    name: "worker_only",
    summary: "Whether a Dockerfile project's one process is a background worker with no HTTP PORT: on or off \
              (default off). Applies from the next deploy",
    required: false,
    flag: false,
};

const UPTIME_ALERTS: Input = Input {
    name: "uptime_alerts_enabled",
    summary: "Whether production down/up is mailed for this project: on or off (default on)",
    required: false,
    flag: false,
};

const UPTIME_RECOVERY: Input = Input {
    name: "uptime_recovery_alerts",
    summary: "Whether recovery (back up) mails are sent after a mailed down: on or off (default on)",
    required: false,
    flag: false,
};

const DOWNTIME_DELAY: Input = Input {
    name: "downtime_alert_delay_seconds",
    summary: "Continuous downtime before a production-down mail, in seconds; default clears the override",
    required: false,
    flag: false,
};

const PAUSE_DEPLOY: Input = Input {
    name: "pause_alerts_during_deploy",
    summary: "Whether deploys pause uptime mail: on, off, or default (inherit the team)",
    required: false,
    flag: false,
};

pub(crate) const CREATE: Operation = Operation {
    id: "projects.create",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/projects",
    cli: &["projects", "create"],
    mcp_tool: "create_project",
    title: "Create a project",
    effect: Effect::ADDS.strangers(),
    summary: "Create a project that deploys a GitHub repository",
    inputs: &[
        Input {
            name: "name",
            summary: "The project's name: lowercase letters, digits, single hyphens",
            required: true,
            flag: false,
        },
        Input { name: "repo", summary: "The GitHub repository, as owner/name", required: true, flag: false },
        ROOT_DIRECTORY,
        PRODUCTION_BRANCH,
        DOCKERFILE_PATH,
        NODE_VERSION,
    ],
};

pub(crate) const UPDATE: Operation = Operation {
    id: "projects.update",
    guard: Guard::Production,
    method: Method::Put,
    path: "/v1/projects/{name}",
    cli: &["projects", "update"],
    mcp_tool: "update_project",
    title: "Change a project's settings",
    effect: Effect::OVERWRITES.strangers(),
    summary: "Change a project's settings: where it lives, its production branch, its memory and its build \
              settings apply from its next deploy, when it freezes at once, whether auto-deploy and branch previews run, whether a \
              Dockerfile runs as a worker only, and uptime alert prefs",
    inputs: &[
        PROJECT,
        ROOT_DIRECTORY,
        NEW_PRODUCTION_BRANCH,
        FREEZE_PREVIEWS,
        FREEZE_PRODUCTION,
        MEMORY_PRODUCTION,
        MEMORY_PREVIEWS,
        INSTALL_COMMAND,
        BUILD_COMMAND,
        OUTPUT_DIRECTORY,
        DEV_COMMAND,
        DOCKERFILE_PATH,
        NODE_VERSION,
        BRANCH_PREVIEWS,
        AUTO_DEPLOY,
        WORKER_ONLY,
        UPTIME_ALERTS,
        UPTIME_RECOVERY,
        DOWNTIME_DELAY,
        PAUSE_DEPLOY,
    ],
};

/// Deleting a project (decision 0193): guarded as production's, as every operation on a project's path is, and held
/// further by the control plane to a person or the operator, so no agent token deletes a project.
pub(crate) const DELETE: Operation = Operation {
    id: "projects.delete",
    guard: Guard::Production,
    method: Method::Delete,
    path: "/v1/projects/{name}",
    cli: &["projects", "delete"],
    mcp_tool: "delete_project",
    title: "Delete a project",
    effect: Effect::OVERWRITES,
    summary: "Delete a project: its deployments, variables, domains and the rest go with it, its apps stop, and its \
              servers get their memory back; a person or the operator only, never an agent token",
    inputs: &[PROJECT],
};

/// Stopping a project (decision 1829). Guarded as `DELETE` is, and held to a person or the operator likewise.
pub(crate) const STOP: Operation = Operation {
    id: "projects.stop",
    guard: Guard::Production,
    method: Method::Post,
    path: "/v1/projects/{name}/stop",
    cli: &["projects", "stop"],
    mcp_tool: "stop_project",
    title: "Stop a project",
    effect: Effect::OVERWRITES.strangers(),
    summary: "Stop a project: its production, previews, workers, crons and background jobs, until it is started again. \
              Its variables, domains and deployments stay, and a push does not start it; a person or the operator only, \
              never an agent token",
    inputs: &[PROJECT],
};

/// Starting it again: what production points at runs, and nothing is built.
pub(crate) const START: Operation = Operation {
    id: "projects.start",
    guard: Guard::Production,
    method: Method::Post,
    path: "/v1/projects/{name}/start",
    cli: &["projects", "start"],
    mcp_tool: "start_project",
    title: "Start a stopped project",
    effect: Effect::ADDS.strangers(),
    summary: "Start a stopped project again as it was: nothing is built, and its production and previews run the \
              deployments they had; a person or the operator only, never an agent token",
    inputs: &[PROJECT],
};
