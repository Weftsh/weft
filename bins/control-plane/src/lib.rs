//! The control plane: accounts, projects and deployments, served over one HTTP API that the dashboard,
//! the CLI, the MCP server and agents all use. It holds config and state only; it never runs customer code.

mod abuse_settings;
mod agent_report;
pub mod alerts;
mod analytics;
pub mod api_limits;
pub mod autoscaler;
pub mod billing;
pub mod buckets;
pub mod changes;
mod cloud;
pub mod config;
pub mod cookie_reach;
pub mod domain_check_settings;
pub mod domain_checks;
pub mod edge;
pub mod egress;
pub mod failover;
#[cfg(test)]
mod fixtures;
mod github;
mod github_app;
mod http;
mod idempotency;
mod importer;
mod install_stamp;
pub mod job_upkeep;
pub mod loops;
pub mod mail_settings;
pub mod moving;
pub mod names;
mod names_settings;
pub mod offline;
mod pull_requests;
mod refusals;
pub mod rekeying;
mod release_key;
pub mod reputation;
mod scopes;
pub mod secret_keys;
mod shell;
pub mod state;
mod state_uses;
mod state_with;
pub mod stopping;
mod stores;
mod stranded;
mod stripe_settings;
pub mod telemetry;
pub mod upload_sweep;
pub mod uptime;
mod web_risk_settings;

pub use config::{CloudApis, Config};
pub use http::router;
pub use state::{AppState, InMemory, Postgres, StoreSet, Stores};
pub use web_risk_settings::WebRiskSettings;
