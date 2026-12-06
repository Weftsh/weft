//! Shared test support. This crate is test code: a broken contract must fail loudly, so the no-panic lints
//! that hold everywhere else are lifted here, and only here.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

pub mod abuse_store;
pub mod account_store;
pub mod activity_store;
pub mod allowance_store;
pub mod analytics;
pub mod background_jobs;
pub mod billing_provider;
pub mod billing_store;
pub mod blob_store;
pub mod build_cache;
pub mod bypass_store;
pub mod certificate_authority;
pub mod change_feed;
pub mod cloud_store;
pub mod compute_provider;
pub mod config_source;
pub mod deployment_store;
pub mod disk_write_store;
pub mod dns;
pub mod domain_store;
pub mod edge_store;
pub mod env_store;
pub mod framework_detector;
pub mod github_app;
pub mod github_sign_in;
pub mod idempotency_store;
pub mod image_builder;
pub mod image_fetcher;
pub mod image_optimizer;
pub mod importer;
pub mod installation_store;
pub mod job_queue;
pub mod log_store;
pub mod message_auth;
pub mod metric_store;
pub mod move_store;
pub mod object_store;
pub mod project_store;
pub mod pull_requests;
pub mod remote_shell;
pub mod rollout_store;
mod run;
pub mod runtime;
pub mod sealer;
pub mod server_store;
pub mod signatures;
pub mod ssh_keys;
pub mod storage_store;
pub mod tokens;
pub mod toolchains;
pub mod uptime_probe;
pub mod uptime_store;
pub mod url_reputation;

pub use run::{TempDir, all_at_once, block_on};
