//! The `ServerStore` contract's cases on whose a server is: the team's whose agent called first, which one call alone
//! did, and where one team's apps are placed: whose server it is decides, never whose app.

use weft_domain::{AgentReport, EnvTarget, Timestamp};
use weft_ports::{Heartbeat, ServerStore};

use super::{ours, placement, seen, server, team};

/// Two teams whose apps stand between each other's in the order of `placements`. `srv_quiet` is buried with an app on
/// it, so it is a retired server that has one; `srv_new` has no record yet, so it is no team's.
pub async fn lists_the_placements_on_a_teams_own_servers_alone(store: &impl ServerStore) {
    use EnvTarget::{Preview, Production};
    seen(store, "srv_a").await;
    let at = Timestamp::from_millis(1);
    let theirs = team("team_b");
    let report = weft_domain::AgentReport::new("0.1.0", Some(4096));
    store.seen(&server("srv_b"), &theirs, &report, at).await.unwrap();
    let placed = [
        placement("prj_4", Production, "srv_quiet", 1),
        placement("prj_3", Production, "srv_b", 2),
        placement("prj_2", Production, "srv_a", 3),
        placement("prj_2", Preview, "srv_b", 4),
        placement("prj_1", Production, "srv_b", 5),
        placement("prj_0", Preview, "srv_a", 6),
        placement("prj_5", Production, "srv_new", 7),
    ];
    for one in &placed {
        assert_eq!(store.place(one.clone()).await.unwrap().as_ref(), Some(one));
    }
    assert!(store.bury(&server("srv_quiet"), &ours(), at).await.unwrap());

    let [quiet, last, production, preview, first, zeroth, _] = placed;
    let own = [zeroth, production, quiet];
    assert_eq!(store.placements_in(&ours()).await.unwrap(), own, "a retired server's too, by project");
    let others = [first, preview, last];
    assert_eq!(store.placements_in(&theirs).await.unwrap(), others, "whoever else has an app of the project");
    assert_eq!(store.placements_in(&team("team_c")).await.unwrap(), [], "a team with nothing");
}

/// `specs/tla/FirstCall.tla`: a call at the same millisecond as the first is not one, nor is that of a server its team
/// buried, and another team's says nothing but that it is.
pub async fn says_of_one_call_alone_that_it_was_a_servers_first(store: &impl ServerStore) {
    let (report, theirs) = (AgentReport::new("0.1.0", None), team("team_b"));
    let at = Timestamp::from_millis(5);
    let call =
        async |id: &str, of: &weft_domain::TeamId| store.called(&server(id), of, &report, at).await.unwrap();
    assert_eq!(call("srv_1", &ours()).await, Heartbeat::First);
    assert_eq!(call("srv_1", &ours()).await, Heartbeat::Again);
    let before = store.list(&ours()).await.unwrap();
    let newer = AgentReport::new("6.6.6", Some(1));
    let refused = store.called(&server("srv_1"), &theirs, &newer, Timestamp::from_millis(9)).await.unwrap();
    assert_eq!(refused, Heartbeat::AnotherTeams);
    assert_eq!((store.list(&ours()).await.unwrap(), store.list(&theirs).await.unwrap()), (before, vec![]));
    assert_eq!(call("srv_2", &theirs).await, Heartbeat::First, "each server has its own");
    assert!(store.bury(&server("srv_3"), &ours(), at).await.unwrap());
    assert_eq!(call("srv_3", &ours()).await, Heartbeat::Again, "its record was there");
}

pub async fn says_first_to_one_of_many_calls_at_once(store: &impl ServerStore) {
    let (report, at) = (AgentReport::new("0.1.0", None), Timestamp::from_millis(5));
    for n in 0..10 {
        let id = server(&format!("srv_{n}"));
        let of = [ours(), team("team_b")];
        let calls = (0..8).map(|i| store.called(&id, &of[i % 2], &report, at)).collect();
        let answers: Vec<Heartbeat> =
            crate::all_at_once(calls).await.into_iter().map(|answer| answer.unwrap()).collect();
        let count = |what| answers.iter().filter(|answer| **answer == what).count();
        let each = [Heartbeat::First, Heartbeat::Again, Heartbeat::AnotherTeams].map(count);
        assert_eq!(each, [1, 3, 4], "one is the first, and its team's the others: {answers:?}");
    }
}
