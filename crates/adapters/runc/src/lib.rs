//! A `Runtime` over runc (decision 0047): each app process in a container of its own, made from the revision's
//! build folder and the server's own programs, with no image (`config`). The agent as root holds each one to
//! its `AppLimits` in a cgroup and runs the app as its build's owner, never root; an agent that is not root
//! makes them in a user namespace, isolated as well but limited by nothing.
//!
//! runc is the OCI runtime containerd itself drives; the PRD's containerd adds images, which apps here do not
//! use, and nothing a container needs.

mod builds;
mod cli;
mod config;
mod host;
mod image;
mod log;
mod network;
mod runtime;
mod snapshot;
mod usage;

#[cfg(test)]
#[path = "firewall_tests.rs"]
mod firewall_tests;

pub use builds::BuildContainers;
pub use runtime::RuncRuntime;
