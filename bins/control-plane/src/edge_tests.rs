//! What the loop over every team's edge says where it could not look.

use weft_adapter_fakes::CannedProbe;
use weft_adapter_postgres::Shares;
use weft_testkit::{TracedEvent, traced};

use super::*;

/// The level of each line said of `looked`, and its fields, the message among them.
fn said(looked: Vec<Looked>) -> Vec<(String, Vec<(String, String)>)> {
    let ((), lines) = traced(|| say(looked));
    lines.into_iter().map(|TracedEvent { level, fields, .. }| (level, fields.into_iter().collect())).collect()
}

fn line(level: &str, fields: &[(&str, &str)]) -> (String, Vec<(String, String)>) {
    (level.to_owned(), fields.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect())
}

#[tokio::test]
async fn a_store_that_cannot_be_read_is_no_teams_failure() {
    let (state, probe) = (crate::http::tests::state(), CannedProbe::default());
    state.servers.fail_edges(true);
    let look = || edge_every_team(&state, &probe, Timestamp::from_millis(0));
    let looked = look().await;
    // Once by the look that chooses the servers, and once by each cloud's of its own.
    assert_eq!(looked.len(), 1 + CloudKind::ALL.len(), "{looked:?}");
    state.servers.fail_edges(false);
    state.servers.fail_addresses(true);
    let settled = look().await;
    assert_eq!(settled.len(), CloudKind::ALL.len(), "{settled:?}");
    for (whose, outcome) in looked.into_iter().chain(settled) {
        let error = "the server registry is unavailable: it does not answer";
        let failed = line("ERROR", &[("error", error), ("message", "edges were not looked after")]);
        assert_eq!(said(vec![(whose, outcome)]), [failed]);
    }
}

#[test]
fn what_failed_for_one_team_names_it() {
    let team = TeamId::parse("team_two").unwrap();
    let why = "the provider does not answer";
    let failed = said(vec![(Some(team.clone()), Err(why.to_owned()))]);
    let message = ("message", "edges were not looked after");
    assert_eq!(failed, [line("ERROR", &[("error", why), message, ("team", "team_two")])]);
    assert!(said(vec![(Some(team), Ok(Vec::new()))]).is_empty(), "nothing changed");
}

/// However few locks there are (`Shares`), looks that wait on slow clouds leave one for what people ask; and with
/// places for three looks or more, a cloud that hangs leaves places for the others.
#[test]
fn looks_at_edges_never_take_every_lock() {
    for connections in Shares::FEWEST..200 {
        let locks = Shares::of(connections).unwrap().locks();
        let places = EdgePlaces::among(locks);
        let all = places.all.available_permits();
        assert!(all >= 1 && all < locks as usize, "{all} of {locks}");
        assert!(places.each >= 1 && (all < 3 || places.each * CloudKind::ALL.len() <= all));
    }
    let most = EdgePlaces::among(16);
    assert_eq!((most.each, most.all.available_permits()), (3, 9));
}
