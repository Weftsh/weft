//! What the reputation check does where what is in production does not read back, or cannot be read at all: it reads
//! that for every team at once (`crates/application/src/abuse_check.rs`).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::time::timeout;
use weft_adapter_fakes::FakeReputation;
use weft_testkit::traced_through;

use super::super::relay::{new_database, run};
use super::super::teams;

/// Two teams of two productions each, and `team_hubot`'s first alias names no deployment that could be one.
#[tokio::test]
async fn an_alias_that_does_not_read_back_costs_no_other_production_its_check() {
    let url = new_database("reputation_unreadable").await;
    let state = teams::plane(&url).await.with_reputation(Arc::new(FakeReputation::default()));
    teams::two_teams(&state, 2).await;
    let broken = "UPDATE aliases SET current = 'not a deployment' WHERE project = \
                  (SELECT id FROM projects WHERE team = 'team_hubot' ORDER BY name LIMIT 1)";
    run(&url, broken).await;

    let mut checked = BTreeMap::new();
    let (pass, said) = traced_through(crate::reputation::pass(&state, &mut checked)).await;
    let pass = pass.unwrap();
    assert_eq!((pass.asked.len(), checked.len()), (3, 3), "{pass:?}");
    assert!(pass.taken_down.is_empty(), "{pass:?}");
    let left_out = said.iter().filter(|line| line.fields.contains_key("left_out")).count();
    assert_eq!(left_out, 1, "the one left out is said: {said:?}");
}

#[tokio::test]
async fn a_read_that_fails_is_said_and_leaves_every_production_to_the_next_pass() {
    let url = new_database("reputation_unread").await;
    let reputation = Arc::new(FakeReputation::default());
    let state = teams::plane(&url).await.with_reputation(reputation.clone());
    teams::two_teams(&state, 2).await;

    run(&url, "ALTER TABLE aliases RENAME TO aliases_away").await;
    // The loop makes its first pass at once, and then waits a minute for the next.
    // ast-grep-ignore: test-limit-counts-a-halt (a real time, too short for the next)
    let one_pass = timeout(Duration::from_secs(5), crate::reputation::run(state.clone()));
    let (stopped, said) = traced_through(one_pass).await;
    assert!(stopped.is_err(), "the loop ended");
    let told = said.iter().filter(|line| line.message() == "the reputation check was not made").count();
    assert_eq!(told, 1, "{said:?}");
    assert!(reputation.asked().is_empty());

    run(&url, "ALTER TABLE aliases_away RENAME TO aliases").await;
    let pass = crate::reputation::pass(&state, &mut BTreeMap::new()).await.unwrap();
    assert_eq!(pass.asked.len(), 4);
}

/// With nothing listed, a pass reads no deployment, so it costs the same however many are kept.
#[tokio::test]
async fn a_pass_asks_about_every_production_without_reading_a_deployment() {
    let url = new_database("reputation_aliases_alone").await;
    let state = teams::plane(&url).await.with_reputation(Arc::new(FakeReputation::default()));
    teams::two_teams(&state, 2).await;

    run(&url, "ALTER TABLE revisions RENAME TO revisions_away").await;
    let pass = crate::reputation::pass(&state, &mut BTreeMap::new()).await.unwrap();
    assert_eq!(pass.asked.len(), 4, "{pass:?}");
}
