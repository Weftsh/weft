//! The router: on each customer server, it maps a request's hostname to a build and serves it, following the
//! deploy's own redirects, rewrites and headers (Vercel's rules, from the host-neutral `DeploySpec`).
//!
//! A build with a web process is an app: what its files do not answer goes to the app, on this server,
//! where the agent says it listens.
//!
//! It reads only local files the agent writes (`routes.json`, `upstreams.json`, each build and its
//! `.deploy.json`), so it holds no credentials and keeps serving when the control plane is unreachable.
//! Previews open only for someone the router has identified (`preview`): a GitHub sign-in the control plane
//! signed for this host and this browser, that the project's policy still allows, or a bypass token.
//!
//! With TLS on, it serves HTTPS with certificates issued on the server (`tls`, decision 0018), answers the
//! authority's challenges on port 80, and sends plain HTTP to HTTPS for every host that has a certificate.
//!
//! A build that left `.vercel/output` (Vercel's Build Output API) is routed by its own `config.json`, and its
//! Node functions answer through the host the agent runs beside them (`output`, decision 0023).
//!
//! Idle previews are frozen and woken through the agent beside it (`lifecycle`, decision 0017): a request for
//! a frozen app is held while it starts, and a browser is shown a waking page after two seconds.
//!
//! A service that people open in a browser is answered at its address (`service_hosts`), for whoever brings its password
//! (`service_door`, decision 2492).
//!
//! An app moving between the team's servers (`moving`, decision 0071) is held as it leaves, then sent on to the
//! router at its new server (`forward`), which decides who may open it; until then, it serves nothing of it.
//!
//! An edge server (`edge`, decision 0086) passes on each connection for an app on another of its team's servers, its
//! TLS untouched, after a PROXY header naming the visitor (`proxy_v2`), and each plain request with who sent it.

mod access;
mod admitted;
mod again;
mod build_root;
pub mod callers;
mod calls;
mod challenges;
#[cfg(test)]
#[path = "comes_to_tests.rs"]
mod comes_to;
mod compiled;
pub mod config;
mod connections;
mod cookies;
mod crossing;
mod dns01;
pub mod duties;
mod edge;
mod entry;
mod file_body;
mod files;
mod firewall;
pub mod forward;
mod full_metrics;
mod gzip;
pub mod handover;
mod hop;
mod hopped;
pub mod https;
mod identity;
mod image_work;
mod images;
mod kept_body;
mod kept_images;
mod kept_metrics;
mod kept_minute;
pub mod lifecycle;
mod limiter;
pub mod lines;
mod lines_leaving;
mod load;
mod meter;
mod middleware;
mod moving;
mod names;
mod opening;
mod origin_form;
mod output;
mod page_body;
mod page_cache;
mod peers;
mod percent;
mod prefixed;
mod prerender;
mod preview;
mod proxy;
mod proxy_v2;
mod remote_images;
mod replaced;
mod rounds;
mod route_vars;
mod routed;
mod screenshots;
mod serve;
mod service_door;
mod service_hosts;
mod services;
mod services_across;
pub mod serving;
mod signed_pass;
mod smoke;
mod spread_on;
mod state;
mod stopped;
pub mod stopping;
pub mod tls;
#[cfg(test)]
#[path = "told_app_tests.rs"]
mod told_app;
mod transforms;
mod turns;
mod waits;
mod waking;
mod watched;
mod whole;
mod whole_log;

use std::sync::Arc;

/// The router's own readers of what a visitor sends, which the fuzz targets reach (decision 0117): the PROXY header an
/// edge server writes, a URL path to the file it names, and a query's parameters as the preview and image routes read
/// them. Everything else a visitor sends is read by hyper, rustls or the domain.
pub mod parsers {
    pub use crate::build_root::BuildRoot;
    pub use crate::files::{Served, resolve as file_for};
    pub use crate::images::parameter as image_parameter;
    pub use crate::preview::query as preview_query;
    pub use crate::proxy_v2::{
        NotAHeader, extension as proxy_extension, header as write_proxy_header, read as read_proxy_header,
        said as proxy_said,
    };
}

pub use config::Config;
pub use forward::Forwarder;
pub use hop::HopKey;
pub use lifecycle::{AgentLink, Lifecycle, UnixAgent};
pub use state::RouterState;
pub use stopping::{Stop, Stopper};
pub use tls::Certificates;

pub fn router(state: Arc<RouterState>) -> axum::Router {
    axum::Router::new()
        .fallback(serve::handle)
        .layer(axum::middleware::from_fn_with_state(Arc::clone(&state), meter::measure))
        .with_state(state)
}
