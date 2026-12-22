//! What the loop over every team's edge says where it could not look.

use super::*;

#[tokio::test]
async fn a_store_that_cannot_be_read_is_no_teams_failure() {
    let state = crate::http::tests::state();
    state.servers.fail_edges(true);
    let looked = edge_every_team(&state).await;
    // Once by the look that chooses the servers, and once by each cloud's of its own.
    assert_eq!(looked.len(), 1 + CloudKind::ALL.len(), "{looked:?}");
    state.servers.fail_edges(false);
    state.servers.fail_addresses(true);
    let settled = edge_every_team(&state).await;
    assert_eq!(settled.len(), CloudKind::ALL.len(), "{settled:?}");
    for (whose, outcome) in looked.into_iter().chain(settled) {
        let lines = said(whose.as_ref(), &outcome);
        assert_eq!(lines, ["edge: the server registry is unavailable: it does not answer"]);
    }
}

#[test]
fn what_failed_for_one_team_names_it() {
    let team = TeamId::parse("team_two").unwrap();
    let failed = Err("the provider does not answer".to_owned());
    assert_eq!(said(Some(&team), &failed), ["edge: team_two: the provider does not answer"]);
    assert!(said(Some(&team), &Ok(Vec::new())).is_empty(), "nothing changed");
}
