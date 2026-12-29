//! Fuzz targets: what every parser of what reaches Weft from outside must hold for any input (decision 0117). Each
//! target takes bytes and panics when a promise breaks. cargo-fuzz runs them on demand (`cargo xtask fuzz`, the heavy
//! workflow's fuzz job, through the shell in `fuzz/`); every affected run runs them over their seeds and every input
//! a fuzzer found worth keeping (`seeds/<target>/`), so what was once found stays fixed.
//!
//! This crate is test code: a broken promise must fail loudly, so the no-panic lints are lifted here, as in testkit.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

pub mod agent;
pub mod config;
pub mod nameserver;
pub mod router;
pub mod ssh;
pub mod values;

/// A target: bytes in, a panic when a promise breaks.
pub type Target = fn(&[u8]);

/// Every target, by the name cargo-fuzz and the seeds folder know it by.
pub const TARGETS: &[(&str, Target)] = &[
    ("proxy_header", router::proxy_header),
    ("url_path", router::url_path),
    ("name_server", nameserver::name_server),
    ("query", router::query),
    ("route_pattern", values::route_pattern),
    ("request_values", values::request_values),
    ("config_files", config::config_files),
    ("agent_protocol", agent::agent_protocol),
    ("upload_archive", agent::upload_archive),
    ("ssh_log_lines", ssh::ssh_log_lines),
];
