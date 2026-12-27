//! What is past its keeping, dropped every ten minutes: the done background jobs kept a week and the dead ones kept
//! thirty days (decision 0057), the answers kept under idempotency keys for a day (decision 0031), and the sessions
//! that are over (decision 0013). Every control plane runs it; two at once drop each once, since a drop of what is
//! already gone changes nothing.

use std::time::Duration;

use weft_ports::{AccountStore, BackgroundJobStore};

use crate::state::{AppState, Stores};

/// How often what is past its keeping is dropped.
pub const PRUNE_EVERY: Duration = Duration::from_secs(600);

pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(PRUNE_EVERY).await;
        pass(&state).await;
    }
}

pub(crate) async fn pass<S: Stores>(state: &AppState<S>) {
    match state.background_jobs.prune(state.clock.now()).await {
        Ok(0) => {}
        Ok(dropped) => tracing::info!(dropped, "dropped background jobs settled past their keeping"),
        Err(error) => tracing::error!(%error, "could not drop settled background jobs"),
    }
    state.idempotency().forget_expired().await.map(drop).unwrap_or_else(|error| {
        tracing::error!(%error, "could not drop idempotency answers past their day");
    });
    state.accounts.forget_ended_sessions(state.clock.now()).await.map(drop).unwrap_or_else(|error| {
        tracing::error!(%error, "could not drop sessions that are over");
    });
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use weft_adapter_fakes::ManualClock;
    use weft_application::Begun;
    use weft_domain::{Caller, GitHubLogin, GitHubUser, IdempotencyScope, SignedIn, TeamId, Timestamp};

    use super::*;

    /// Nobody comes back: neither the session's browser nor the caller whose answer was kept.
    #[tokio::test]
    async fn one_pass_drops_a_session_that_is_over_and_an_answer_past_its_day() {
        let clock = Arc::new(ManualClock::at(1_000));
        let mut state = crate::http::tests::state();
        state.clock = clock.clone();
        let user = GitHubUser {
            id: 1,
            login: GitHubLogin::parse("octocat").unwrap(),
            name: None,
            orgs: std::iter::once("acme".to_owned()).collect(),
            teams: Default::default(),
            admin_of: Default::default(),
            created_at: None,
        };
        let session = SignedIn { user, until: Timestamp::from_millis(2_000) };
        state.accounts.start_session("digest", session).await.unwrap();
        let scope = IdempotencyScope::of(&TeamId::first(), &Caller::Operator);
        let begun = state.idempotency().begin(&scope, "k", b"asked").await;
        assert_eq!(begun, Ok(Begun::Run));
        pass(&state).await;
        assert!(state.accounts.session("digest").await.unwrap().is_some(), "not over yet");
        clock.advance(Duration::from_secs(24 * 3600 + 1));
        pass(&state).await;
        assert_eq!(state.accounts.session("digest").await.unwrap(), None);
        assert_eq!(state.idempotency().forget_expired().await, Ok(0), "its answer went in the pass");
    }
}
