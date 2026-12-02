//! The router: on each customer server, it maps a request's hostname to a build and serves it, following the
//! deploy's own redirects, rewrites and headers (Vercel's rules, from the host-neutral `DeploySpec`).
//!
//! A build with a web process is an app: what its files do not answer goes to the app, on this server,
//! where the agent says it listens.
//!
//! It reads only local files the agent writes (`routes.json`, `upstreams.json`, each build and its
//! `.deploy.json`), so it holds no credentials and keeps serving when the control plane is unreachable.
//! Previews are refused until GitHub sign-in lands: nothing protected is ever served to an unidentified
//! visitor.

pub mod config;
mod files;
mod proxy;
mod serve;
mod state;

use std::sync::Arc;

pub use config::Config;
pub use state::RouterState;

pub fn router(state: Arc<RouterState>) -> axum::Router {
    axum::Router::new().fallback(serve::handle).with_state(state)
}
