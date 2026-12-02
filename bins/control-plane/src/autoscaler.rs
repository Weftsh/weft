//! The autoscaler's loop (decision 0025): a look at the pool every half minute, on every control plane that
//! runs. Two of them ticking at once never pass an account's limit: a server is made only after a
//! reservation under it, a compare-and-set in the store (`specs/tla/Autoscaler.tla`).

use std::time::Duration;

use weft_application::Release;
use weft_domain::{Activity, TeamId};

use crate::state::{AppState, Stores};

/// How often the pool is looked at. Not a setting: the PRD keeps one, the limit on servers.
pub const EVERY: Duration = Duration::from_secs(30);

/// One look at the pool: the activity-log entry it wrote, if any. A server it makes calls home with its own key.
pub async fn autoscale_once<S: Stores>(state: &AppState<S>) -> Result<Option<Activity>, String> {
    // Clouds are the first team's until they are kept per team (decision 0041).
    let team = TeamId::first();
    let release = Release {
        control_plane: &state.public_url,
        keys: state.server_keys.as_ref(),
        team: &team,
        releases: &state.releases_url,
        version: &state.release_version,
    };
    state.autoscaling(&team).tick(|kind| state.provider(kind), &release).await.map_err(|e| e.to_string())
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
