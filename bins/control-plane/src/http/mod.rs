//! The HTTP API: the routes in `weft_contracts::OPERATIONS`, behind a bearer token (the operator's, a member's
//! personal token, an agent token) or a browser's sign-in session; the sign-in pages a browser uses (decision
//! 0013); and the dashboard's files (decision 0042).

mod abuse;
mod access;
mod add_member;
mod agent;
mod agent_caller;
mod agent_report;
mod agent_services;
mod agent_updates;
mod alerts;
mod allowance;
mod anything_here;
mod api_limits;
mod app_key;
mod app_states;
mod asked_at_github;
mod auth;
mod billing;
mod blobs;
mod bypass;
mod call_signature;
mod canonical;
#[cfg(test)]
mod canonical_last_known_tests;
#[cfg(test)]
mod canonical_tests;
mod challenges;
mod cli_login;
mod cloud_sizes;
mod clouds;
mod codes;
mod cookies;
mod dashboard;
mod deliveries;
mod demo_entry;
mod deploy_plan;
pub(crate) mod deployments;
mod diagnose;
mod disk;
mod domains;
mod drain;
mod edge;
mod env;
mod env_export;
pub(crate) mod failure;
mod failure_servers;
mod feedback;
mod firewall;
mod github;
mod github_app;
mod github_deleted;
mod gone_builds;
mod hooks;
mod hygiene;
mod import;
mod jobs;
mod join;
mod logs;
mod marketplace;
mod mcp_calls;
mod mcp_http;
mod mcp_signed;
mod members;
mod metrics;
mod networks;
mod oauth;
mod oauth_consent;
mod oauth_consent_page;
mod openapi;
mod page_policy;
mod pages;
mod personal_tokens;
mod preview_sign_in;
mod previews;
mod production_key;
mod project_list;
mod project_memory;
mod project_stop;
pub(crate) mod projects;
mod referrals;
mod related;
mod report;
mod router_links;
mod routes;
mod routing_calls;
mod routing_edge;
mod routing_edge_spreads;
mod routing_memory;
mod routing_moves;
mod routing_project;
mod routing_published;
mod routing_read;
mod routing_routers;
mod routing_services;
mod routing_spreads;
mod routing_stopped;
mod routing_table;
mod runs;
mod seals;
mod secret_key;
mod server_key;
mod server_list;
mod servers;
mod share_links;
mod sign_in;
mod smoke;
mod ssh_keys;
mod standing_in;
mod started_by_deploy;
mod stopped_deploys;
mod storage;
mod team;
mod tokens;
pub(crate) mod tools;
mod uploads;
mod uptime;
mod waits;
mod waits_memory;
mod waits_new_server;
mod weft_lines;

pub(crate) use self::app_states::lead_moves;
pub(crate) use self::auth::BySession;
pub(crate) use self::dashboard::page_at;
pub(crate) use self::failure::Failure;
#[cfg(test)]
use self::routes::operations;
pub use self::routes::router;
pub(crate) use self::started_by_deploy::after_deploy;
pub(crate) use self::team::Team;

// Test modules `use super::*` and expect these names from the HTTP module root.
#[cfg(test)]
pub(crate) use crate::state::AppState;
#[cfg(test)]
pub(crate) use axum::Router;

/// The largest browser error report read, a little over what `/v1/client-errors` takes.
pub(super) const LARGEST_CLIENT_ERROR: usize = 32 * 1024;

/// Compares in time that depends only on the length, so a token cannot be guessed byte by byte.
pub(super) fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

#[cfg(test)]
mod open_bodies_tests;
#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
#[path = "secret_key_status_tests.rs"]
mod secret_key_status_tests;
#[cfg(test)]
#[path = "secret_key_tests.rs"]
mod secret_key_tests;

#[cfg(test)]
mod analytics_names_tests;
#[cfg(test)]
#[path = "analytics_tests.rs"]
mod analytics_tests;
#[cfg(test)]
#[path = "audit_tests.rs"]
mod audit_tests;

#[cfg(test)]
#[path = "heartbeat_tests.rs"]
mod heartbeat_tests;

#[cfg(test)]
mod alerts_tests;

#[cfg(test)]
mod report_tests;

#[cfg(test)]
mod sign_in_tests;

#[cfg(test)]
mod team_tests;

#[cfg(test)]
mod reused_login_tests;

#[cfg(test)]
mod referrals_tests;

#[cfg(test)]
mod env_export_age_tests;
#[cfg(test)]
mod env_security_tests;

#[cfg(test)]
mod session_server_tests;

#[cfg(test)]
mod session_tests;

#[cfg(test)]
mod held_claim_tests;

#[cfg(test)]
mod dashboard_tests;

#[cfg(test)]
mod app_key_tests;
#[cfg(test)]
#[path = "deliveries_tests.rs"]
mod deliveries_tests;
#[cfg(test)]
#[path = "domains_tests.rs"]
mod domains_tests;
#[cfg(test)]
#[path = "firewall_tests.rs"]
mod firewall_tests;
#[cfg(test)]
#[path = "freeze_tests.rs"]
mod freeze_tests;
#[cfg(test)]
#[path = "jobs_tests.rs"]
mod jobs_tests;
#[cfg(test)]
#[path = "networks_tests.rs"]
mod networks_tests;
#[cfg(test)]
#[path = "production_branch_tests.rs"]
mod production_branch_tests;

#[cfg(test)]
mod abuse_tests;
#[cfg(test)]
mod access_tests;
#[cfg(test)]
mod add_member_tests;
#[cfg(test)]
mod agent_updates_tests;
#[cfg(test)]
mod app_states_tests;
#[cfg(test)]
mod build_log_tests;
#[cfg(test)]
mod callers_tests;
#[cfg(test)]
mod claim_lines_tests;
#[cfg(test)]
mod clouds_tests;
#[cfg(test)]
mod database_trips_tests;
#[cfg(test)]
mod deployment_tests;
#[cfg(test)]
mod diagnose_tests;
#[cfg(test)]
mod disk_tests;
#[cfg(test)]
mod hooks_events_ahead_tests;
#[cfg(test)]
mod hooks_events_tests;
#[cfg(test)]
mod hooks_tests;
#[cfg(test)]
mod hygiene_tests;
#[cfg(test)]
mod job_details_teams_tests;
#[cfg(test)]
mod marketplace_tests;
#[cfg(test)]
mod metrics_tests;
#[cfg(test)]
mod moves_tests;
#[cfg(test)]
mod oauth_chatgpt_tests;
#[cfg(test)]
mod oauth_github_tests;
#[cfg(test)]
mod oauth_web_tests;
#[cfg(test)]
mod older_agent_tests;
#[cfg(test)]
mod operation_inputs_tests;
#[cfg(test)]
mod posthog_logs_tests;
#[cfg(test)]
mod previews_tests;
#[cfg(test)]
mod project_limits_tests;
#[cfg(test)]
mod project_list_teams_tests;
#[cfg(test)]
mod project_pages_teams_tests;
#[cfg(test)]
mod project_tabs_teams_tests;
#[cfg(test)]
mod router_links_tests;
#[cfg(test)]
mod routing_openers_teams_tests;
#[cfg(test)]
mod routing_places_teams_tests;
#[cfg(test)]
mod routing_serving_teams_tests;
#[cfg(test)]
mod runs_tests;
#[cfg(test)]
mod scope_attack_tests;
#[cfg(test)]
mod server_list_teams_tests;
#[cfg(test)]
mod server_list_tests;
#[cfg(test)]
mod settings_and_market_teams_tests;
#[cfg(test)]
mod smoke_tests;
#[cfg(test)]
mod spreads_tests;
#[cfg(test)]
mod standing_in_tests;
#[cfg(test)]
mod standing_tests;
#[cfg(test)]
mod stopped_said_tests;
#[cfg(test)]
mod timing_tests;
#[cfg(test)]
mod uploads_tests;
#[cfg(test)]
mod uptime_tests;
#[cfg(test)]
mod weft_lines_tests;
#[cfg(test)]
mod weft_logs_tests;
