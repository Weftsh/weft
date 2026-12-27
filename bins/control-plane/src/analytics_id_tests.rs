//! Teams' ids in product analytics, and the key they are made with.

use std::collections::BTreeSet;
use std::convert::Infallible;

use super::*;
use crate::http::tests::state;

const KEY: &str = "00000000-0000-4000-8000-000000000001";

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

/// The same answer the query in `docs/self-hosting.md` gives on Postgres (`tests_analytics_key.rs`).
#[test]
fn makes_the_id_the_query_in_the_guide_finds() {
    assert_eq!(
        AnalyticsKey::new(KEY).id_of(&team("team_gh_alice")).to_string(),
        "anon_faba32f2f6a3989a24b65c06"
    );
}

#[test]
fn control_planes_with_one_key_know_a_team_by_one_id_and_with_another_by_another() {
    let alice = team("team_gh_alice");
    let with = |key| state().with_analytics_key(AnalyticsKey::new(key)).analytics_id(&alice);
    assert_eq!(with(KEY), with(KEY));
    assert_ne!(with(KEY), with("00000000-0000-4000-8000-000000000002"));
    assert_ne!(
        state().analytics_id(&alice),
        state().analytics_id(&alice),
        "without a database, each its own"
    );
}

#[test]
fn no_two_teams_have_the_same_id() {
    let key = AnalyticsKey::new(KEY);
    let ids: BTreeSet<_> = (0..10_000).map(|n| key.id_of(&team(&format!("team_gh_{n}")))).collect();
    assert_eq!(ids.len(), 10_000);
}

#[test]
fn printing_it_shows_no_key() {
    let state = state().with_analytics_key(AnalyticsKey::new(KEY));
    let printed = format!("{:?} {state:?}", state.database.analytics_key);
    assert!(printed.contains("AnalyticsKey") && !printed.contains(KEY), "{printed}");
}

#[tokio::test]
async fn a_key_that_cannot_be_read_stops_the_start_and_says_why() {
    let refused = AnalyticsKey::read(true, async { Err::<String, _>("no such table") }).await.unwrap_err();
    let said = refused.to_string();
    assert!(said.contains("WEFT_POSTHOG_KEY") && said.ends_with("analytics_key: no such table"), "{said}");
    let read = AnalyticsKey::read(true, async { Ok::<_, Infallible>(KEY.to_owned()) }).await.unwrap();
    assert_eq!(read.id_of(&team("team_1")), AnalyticsKey::new(KEY).id_of(&team("team_1")));
}

#[tokio::test]
async fn nothing_is_read_when_nothing_is_sent() {
    let read = async { panic!("the key was read") as Result<String, Infallible> };
    AnalyticsKey::read(false, read).await.unwrap();
}
