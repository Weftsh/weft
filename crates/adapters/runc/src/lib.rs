//! A `Runtime` over runc (decision 0047): each app process in a container of its own, made from the revision's
//! build folder and the server's own programs, with no image (`config`). The agent as root holds each one to
//! its `AppLimits` in a cgroup and runs the app as its build's owner, never root; an agent that is not root
//! makes them in a user namespace, isolated as well, and holds them to their limits in the cgroup systemd hands
//! its unit (`delegation`), or to nothing where it was handed none.
//!
//! Where the runtime is root it runs a service of a team's too, such as its database, from the image it is published
//! as, as an ordinary user (`services`), and commands in it, such as a dump (`service_commands`).
//!
//! runc is the OCI runtime containerd itself drives; the PRD's containerd adds images, which apps here do not
//! use, and nothing a container needs.

mod builds;
mod check;
mod cli;
mod config;
mod delegation;
mod held_to;
mod host;
mod image;
mod isolation;
mod launch;
mod limits;
mod names;
mod network;
mod procs;
mod roots;
mod runtime;
mod seccomp;
mod seen;
mod service;
mod service_client;
mod service_commands;
mod service_pins;
mod service_wire;
mod services;
mod snapshot;
mod sources;
mod taken_over;
mod usage;

#[cfg(test)]
#[path = "authorized_keys_tests.rs"]
mod authorized_keys_tests;
#[cfg(test)]
#[path = "calls_tests.rs"]
pub(crate) mod calls_tests;
#[cfg(test)]
#[path = "firewall_tests.rs"]
mod firewall_tests;
#[cfg(test)]
#[path = "lockdown_tests.rs"]
mod lockdown_tests;
#[cfg(test)]
#[path = "ssh_guard_tests.rs"]
mod ssh_guard_tests;
#[cfg(test)]
#[path = "gvisor_tests.rs"]
mod with_runsc;

pub use builds::BuildContainers;
pub use cli::Engine;
pub use runtime::RuncRuntime;
pub use service::RuntimeService;
pub use service_client::ServiceRuntime;
pub use service_pins::CALLS_HOSTS;
