//! Use cases: what Weft does, written against ports so every one runs in tests with fakes.

pub mod accounts;
pub mod agent_tokens;
pub mod autoscaling;
pub mod builds;
pub mod bypass;
pub mod clouds;
pub mod connect;
pub mod crons;
pub mod deploy_config;
pub mod deployments;
pub mod domains;
pub mod env_vars;
pub mod github_app;
pub mod idempotency;
pub mod import_plan;
pub mod install;
pub mod logs;
pub mod metrics;
pub mod names;
pub mod not_run_yet;
pub mod placing;
pub mod preview_comments;
pub mod processes;
pub mod projects;
pub mod rebuilds;
pub mod server_build;
pub mod server_install;
pub mod server_keys;
mod server_upkeep;
pub mod servers;
pub mod storage;
pub mod storage_check;
pub mod uptime;

pub use accounts::{AccountError, Accounts, SessionCaller};
pub use agent_tokens::NewAgentToken;
pub use autoscaling::{AUTOSCALER, AutoscaleError, Autoscaling, pool_of};
pub use builds::{BuildError, BuildPolicy, Builds, DeployPlan};
pub use bypass::{Bypass, BypassError};
pub use clouds::{CLOUD_TAG, CloudError, Clouds};
pub use connect::{Connect, ConnectError, ssh_key_context};
pub use crons::{DueCron, LONGEST_LOOK_BACK, Production, due_crons, minute_of, window};
pub use deploy_config::{resolve_config, resolve_deploy};
pub use deployments::{DeployError, DeploymentList, Deployments};
pub use domains::{Domains, DomainsError};
pub use env_vars::{EnvListing, EnvSet, EnvVarError, EnvVars};
pub use github_app::{AppError, AppRepositories, GitHubApps};
pub use idempotency::{Begun, Idempotency, IdempotencyError};
pub use import_plan::{ImportPlan, PlannedVariable, plan_import};
pub use install::{InstallSettings, UnsafeSetting, install_script};
pub use logs::{Logs, LogsError, redact};
pub use metrics::{DEFAULT_MINUTES, MAX_ROWS_PER_BATCH, Metrics, MetricsError, Minute};
pub use names::{Names, NamesError, Pass};
pub use not_run_yet::note_what_is_not_run_yet;
pub use placing::{Placing, app_of};
pub use preview_comments::{PreviewComments, PreviewNote, comment_body, marker};
pub use processes::{
    ProcessPlan, STABLE_AFTER, WantedProcess, plan_processes, process_id, replica_id, restart_delay,
    wanted_processes,
};
pub use projects::{NewProject, ProjectError, Projects};
pub use server_build::{BuildOutcome, BuildRequest, BuildTools, run_build};
pub use server_install::{FACTS_COMMAND, Install, InstallError, Installed, Release, read_facts};
pub use server_keys::ServerKeys;
pub use servers::{LabelServerError, Servers};
pub use storage::{BucketAccess, Storage, StorageError};
pub use storage_check::{StorageCheckError, check_storage};
