//! The autoscaler's loop (decision 0025): a look at the pool every half minute, on every control plane that
//! runs. Two of them ticking at once never pass an account's limit: a server is made only after a
//! reservation under it, a compare-and-set in the store (`specs/tla/Autoscaler.tla`).

use std::time::Duration;

use weft_application::Release;
use weft_domain::Activity;

use crate::state::{AppState, Stores};

/// How often the pool is looked at. Not a setting: the PRD keeps one, the limit on servers.
pub const EVERY: Duration = Duration::from_secs(30);

/// One look at the pool: the activity-log entry it wrote, if any. Nothing while agents are off, since a new
/// server would have no token to call home with.
pub async fn autoscale_once<S: Stores>(state: &AppState<S>) -> Result<Option<Activity>, String> {
    let Some(agent_token) = state.agent_token.as_deref() else { return Ok(None) };
    let release = Release {
        control_plane: &state.public_url,
        agent_token,
        releases: &state.releases_url,
        version: &state.release_version,
    };
    state.autoscaling().tick(|kind| state.provider(kind), &release).await.map_err(|e| e.to_string())
}

/// Looks at the pool every `EVERY` until the process stops, saying in its log what it did.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(EVERY).await;
        match autoscale_once(&state).await {
            Ok(Some(entry)) => eprintln!("autoscaler: {}: {}", entry.what, entry.why),
            Ok(None) => {}
            Err(error) => eprintln!("autoscaler: {error}"),
        }
    }
}
