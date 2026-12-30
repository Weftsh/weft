//! The `Analytics` and `ControlPlaneLog` contracts against a real PostHog project, on demand (`.github/workflows/vendors.yml`, decision
//! 0125), answering for what the stand-ins in `tests.rs` and `logs_tests.rs` answer for here.
//!
//! ```sh
//! WEFT_POSTHOG_KEY=phc_... WEFT_POSTHOG_HOST=https://eu.i.posthog.com \
//!   cargo nextest run -p weft-adapter-posthog --features posthog project_tests
//! ```
//!
//! The key is the project's API key and the host its instance, as an operator gives the control plane (PostHog's US
//! instance when `WEFT_POSTHOG_HOST` is not set). The events are the contract's own, by `weft-contract` and dated
//! 1970, so they are easy to find and leave out. PostHog answers a batch before it ingests it: the run proves that
//! PostHog takes a batch as Weft sends it (its host, path, body and key), not what it makes of the events afterwards. The log
//! lines are of the module `weft-contract` and dated 1970 too, and are taken the same way.

use weft_reach::Trust;
use weft_testkit::real::setting;

use super::PostHog;

async fn project() -> (PostHog, ()) {
    let host = std::env::var("WEFT_POSTHOG_HOST").ok().filter(|host| !host.is_empty());
    let host = host.unwrap_or_else(|| "https://us.i.posthog.com".to_owned());
    (PostHog::new(&host, &setting("WEFT_POSTHOG_KEY"), &Trust::default()), ())
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::analytics_contract!(async project(), run);
weft_testkit::control_plane_log_contract!(async project(), run);
