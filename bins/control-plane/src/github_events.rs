//! Whether GitHub sends Weft's App the events Weft acts on. A person ticks them by hand in the App's settings, and one
//! left out leaves no trace: without `push`, nothing deploys through the App. So the control plane asks GitHub as it
//! starts, and once a day after, and says in its log what it found. It only reads: nothing else waits for it or fails
//! with it.

use std::collections::BTreeSet;
use std::time::Duration;

use weft_ports::GitHubError;

use crate::state::{AppState, Stores};

/// How long after one check the next is, however the one before went.
pub const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// The events the App must be subscribed to: what `deliver` (`http/github.rs`) acts on. `installation`, which it acts
/// on too, is not one of them: GitHub sends that to every App and no App can subscribe to it, so it is never in
/// GitHub's answer.
pub const NEEDED: [&str; 2] = ["push", "pull_request"];

/// One check, as what the log says of it: an `Err` for whatever a person has to see to, or that could not be checked.
/// Nothing is asked, and nothing said, without a GitHub App.
pub async fn pass<S: Stores>(state: &AppState<S>) -> Option<Result<String, String>> {
    Some(said(state.weft_app.as_ref()?.events().await))
}

/// Runs a check every [`EVERY`] until the process stops, saying in its log what each found.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        match pass(&state).await {
            Some(Ok(found)) => tracing::info!(%found, "checked the events of the GitHub App"),
            Some(Err(error)) => tracing::warn!(%error, "the events of the GitHub App need a look"),
            None => {}
        }
        tokio::time::sleep(EVERY).await;
    }
}

fn said(subscribed: Result<BTreeSet<String>, GitHubError>) -> Result<String, String> {
    let subscribed = match subscribed {
        Ok(subscribed) => subscribed,
        // The reason alone: the error's own words are about a sign-in.
        Err(GitHubError::Refused(why) | GitHubError::Unavailable(why)) => {
            return Err(format!(
                "could not check which events the GitHub App is sent, and tries again in a day: {why}"
            ));
        }
    };
    let missing: Vec<&str> = NEEDED.into_iter().filter(|event| !subscribed.contains(*event)).collect();
    if missing.is_empty() {
        return Ok(format!("the GitHub App is sent every event Weft acts on: {}", NEEDED.join(", ")));
    }
    Err(format!(
        "the GitHub App is not sent {}, which Weft acts on: turn {} on under 'Permissions & events' in the App's \
         settings on GitHub",
        missing.join(" and "),
        if missing.len() == 1 { "it" } else { "both" }
    ))
}

#[cfg(test)]
#[path = "github_events_tests.rs"]
mod tests;
