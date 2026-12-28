//! Stopping a project in memory: held to what `crates/adapters/postgres/src/tests_project_stops.rs` holds Postgres to.

use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::ManualClock;
use weft_domain::{ProjectSlug, Stopping, TeamId, Timestamp};
use weft_ports::Clock;
use weft_testkit::stopping_projects;

use super::StopProject;
use crate::http::tests::state;
use crate::state::InMemory;

/// Each a test of its own: a case of the testkit's, over a control plane whose clock is at each stop's moment.
macro_rules! holds_to {
    ($($case:ident),+ $(,)?) => {$(
        #[tokio::test]
        async fn $case() {
            let clock = Arc::new(ManualClock::at(1));
            let mut state = state();
            state.clock = clock.clone();
            let stop = async |team: &TeamId, name: &ProjectSlug, by: &str, at: Timestamp| -> Stopping {
                clock.advance(Duration::from_millis(at.as_millis() - clock.now().as_millis()));
                InMemory::stop_project(&state, team, name, by).await.unwrap()
            };
            stopping_projects::$case(&*state.projects, &*state.servers, stop).await;
        }
    )+};
}

holds_to!(
    asks_every_server_of_the_team_and_no_other,
    stops_no_other_project,
    moves_only_the_number_of_a_project_stopped_again,
    gives_a_stop_after_a_start_the_next_number,
    stops_the_deploy_that_was_to_start_a_project,
);
