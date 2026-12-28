//! The `EdgeStore` contract: `weft_testkit::edge_store_contract!(async make(), run)`, for a store that keeps servers
//! too. That a second holder of a team's lock waits is each adapter's own test: it needs two at once.

use std::collections::BTreeSet;

use weft_domain::edge_asked::Giving;
use weft_domain::{AgentReport, CloudKind, EdgeAsked, EdgeRecord, ServerId, Standing, TeamId, Timestamp};
use weft_ports::{EdgeStore, EdgeWritten, ServerStore};

use crate::server_store::{ours, server, team};

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

pub(crate) async fn called_in(store: &impl ServerStore, id: &str, of: &TeamId) {
    store.seen(&server(id), of, &AgentReport::new("0.1.0", Some(4096)), at(1)).await.unwrap();
}

/// `of`'s edge, held by `holder` with `standby` standing by.
pub(crate) fn edge(of: &TeamId, holder: &str, standby: &str) -> EdgeRecord {
    EdgeRecord {
        team: of.clone(),
        cloud: CloudKind::Hetzner,
        address_id: "4711".into(),
        address: "203.0.113.50".parse().unwrap(),
        region: Some("fsn1".into()),
        holder: Some(server(holder)),
        standby: Some(server(standby)),
        routes: Default::default(),
        revision: 0,
        since: at(10),
        ending: None,
        names_left: None,
        read_at: None,
    }
}

pub(crate) fn written(outcome: EdgeWritten) -> EdgeRecord {
    match outcome {
        EdgeWritten::Done(record) => *record,
        other => panic!("not written: {other:?}"),
    }
}

pub async fn starts_one_edge_per_team_at_revision_one(store: &(impl ServerStore + EdgeStore)) {
    called_in(store, "srv_1", &ours()).await;
    called_in(store, "srv_2", &ours()).await;
    assert_eq!(store.edge(&ours()).await.unwrap(), None);
    let started = written(store.start_edge(&edge(&ours(), "srv_1", "srv_2")).await.unwrap());
    assert_eq!(started, EdgeRecord { revision: 1, ..edge(&ours(), "srv_1", "srv_2") });
    assert_eq!(store.edge(&ours()).await.unwrap(), Some(started));
    let again = store.start_edge(&edge(&ours(), "srv_2", "srv_1")).await.unwrap();
    assert_eq!(again, EdgeWritten::Stale, "a team has one edge");
    assert_eq!(store.edge(&team("team_other")).await.unwrap(), None);
}

/// The edges of many teams at once are what each asked team's own read answers, and no other team's.
pub async fn answers_with_the_edge_of_each_of_the_teams_asked_for(store: &(impl ServerStore + EdgeStore)) {
    let mut started = Vec::new();
    for of in ["team_c", "team_b", "team_a"].map(team) {
        let [holder, standby] = ["holder", "standby"].map(|name| format!("srv_{name}_{of}"));
        called_in(store, &holder, &of).await;
        called_in(store, &standby, &of).await;
        started.push(written(store.start_edge(&edge(&of, &holder, &standby)).await.unwrap()));
    }
    let asked = ["team_c", "team_none", "team_a", "team_c"].map(team);
    let kept = |i: usize| Ok(Some(started[i].clone()));
    let expected = [(team("team_a"), kept(2)), (team("team_c"), kept(0)), (team("team_none"), Ok(None))];
    assert_eq!(store.edges_of(&asked).await.unwrap(), expected.into(), "and nothing of team_b's");
    assert!(store.edges_of(&[]).await.unwrap().is_empty(), "no team asked for is no answer");
}

pub async fn starts_no_edge_naming_a_server_that_is_not_an_active_one_of_the_team(
    store: &(impl ServerStore + EdgeStore),
) {
    called_in(store, "srv_1", &ours()).await;
    called_in(store, "srv_2", &ours()).await;
    called_in(store, "srv_9", &team("team_other")).await;
    let theirs = store.start_edge(&edge(&ours(), "srv_1", "srv_9")).await.unwrap();
    assert_eq!(theirs, EdgeWritten::NotActive(server("srv_9")));
    let unknown = store.start_edge(&edge(&ours(), "srv_404", "srv_1")).await.unwrap();
    assert_eq!(unknown, EdgeWritten::NotActive(server("srv_404")));
    assert!(store.stand(&server("srv_2"), Standing::Active, Standing::Draining, false).await.unwrap());
    let draining = store.start_edge(&edge(&ours(), "srv_1", "srv_2")).await.unwrap();
    assert_eq!(draining, EdgeWritten::NotActive(server("srv_2")));
    assert_eq!(store.edge(&ours()).await.unwrap(), None);
}

pub async fn chooses_a_holder_and_standby_only_at_the_revision_it_read(
    store: &(impl ServerStore + EdgeStore),
) {
    for id in ["srv_1", "srv_2", "srv_3"] {
        called_in(store, id, &ours()).await;
    }
    written(store.start_edge(&edge(&ours(), "srv_1", "srv_2")).await.unwrap());
    let (two, three) = (server("srv_2"), server("srv_3"));
    let chosen = written(store.choose_edge(&ours(), 1, Some(&two), Some(&three)).await.unwrap());
    assert_eq!(
        (chosen.holder.as_ref(), chosen.standby.as_ref(), chosen.revision),
        (Some(&two), Some(&three), 2)
    );
    assert_eq!(store.edge(&ours()).await.unwrap(), Some(chosen));
    let late = store.choose_edge(&ours(), 1, Some(&three), None).await.unwrap();
    assert_eq!(late, EdgeWritten::Stale, "another control plane wrote first");
    let nobody = written(store.choose_edge(&ours(), 2, None, None).await.unwrap());
    assert_eq!((nobody.holder, nobody.standby, nobody.revision), (None, None, 3));
    let none = store.choose_edge(&team("team_other"), 1, None, None).await.unwrap();
    assert_eq!(none, EdgeWritten::Stale, "a team with no edge");
}

pub async fn chooses_no_server_as_it_stops_standing_active(store: &(impl ServerStore + EdgeStore)) {
    for id in ["srv_1", "srv_2", "srv_3"] {
        called_in(store, id, &ours()).await;
    }
    written(store.start_edge(&edge(&ours(), "srv_1", "srv_2")).await.unwrap());
    assert!(store.stand(&server("srv_3"), Standing::Active, Standing::Draining, false).await.unwrap());
    let (one, three) = (server("srv_1"), server("srv_3"));
    let draining = store.choose_edge(&ours(), 1, Some(&one), Some(&three)).await.unwrap();
    assert_eq!(draining, EdgeWritten::NotActive(three.clone()), "judged against the servers as they stand");
    assert_eq!(store.edge(&ours()).await.unwrap().map(|e| e.revision), Some(1));
    assert!(store.stand(&three, Standing::Draining, Standing::Active, false).await.unwrap());
    written(store.choose_edge(&ours(), 1, Some(&one), Some(&three)).await.unwrap());
}

pub async fn ends_and_forgets_an_edge_only_at_its_revision(store: &(impl ServerStore + EdgeStore)) {
    called_in(store, "srv_1", &ours()).await;
    called_in(store, "srv_2", &ours()).await;
    written(store.start_edge(&edge(&ours(), "srv_1", "srv_2")).await.unwrap());
    assert_eq!(store.end_edge(&ours(), 7, at(50)).await.unwrap(), EdgeWritten::Stale);
    let ended = written(store.end_edge(&ours(), 1, at(50)).await.unwrap());
    assert_eq!(
        (ended.ending, ended.revision, ended.holder.clone()),
        (Some(at(50)), 2, Some(server("srv_1")))
    );
    let chosen = store.choose_edge(&ours(), 2, Some(&server("srv_2")), None).await.unwrap();
    assert_eq!(chosen, EdgeWritten::Stale, "an edge turned off chooses no one");
    assert!(!store.forget_edge(&ours(), 1).await.unwrap(), "not at the revision it read");
    assert_eq!(store.edge(&ours()).await.unwrap(), Some(ended));
    assert!(store.forget_edge(&ours(), 2).await.unwrap());
    assert_eq!(store.edge(&ours()).await.unwrap(), None);
    assert!(!store.forget_edge(&ours(), 2).await.unwrap(), "gone already");
}

async fn two_called_in(store: &impl ServerStore) {
    called_in(store, "srv_1", &ours()).await;
    called_in(store, "srv_2", &ours()).await;
}

/// No name is recorded as having left the address by one that read each of these.
async fn none_left(store: &impl EdgeStore, read: [(&EdgeRecord, &str); 2]) {
    for (edge, why) in read {
        assert!(!store.edge_names_left(edge, at(60)).await.unwrap(), "{why}");
    }
}

pub async fn records_once_that_the_names_left_an_address_turned_off(store: &(impl ServerStore + EdgeStore)) {
    two_called_in(store).await;
    let asked = edge(&ours(), "srv_1", "srv_2");
    assert!(!store.edge_names_left(&asked, at(20)).await.unwrap(), "no edge");
    let started = written(store.start_edge(&asked).await.unwrap());
    assert!(!store.edge_names_left(&started, at(30)).await.unwrap(), "every name points there");
    let ended = written(store.end_edge(&ours(), 1, at(50)).await.unwrap());
    assert_eq!(ended.names_left, None);
    let another = EdgeRecord { address_id: "4712".into(), ..ended.clone() };
    none_left(store, [(&another, "another address"), (&started, "read before it was turned off")]).await;
    assert!(store.edge_names_left(&ended, at(70)).await.unwrap());
    assert!(!store.edge_names_left(&ended, at(80)).await.unwrap(), "once");
    assert_eq!(store.edge(&ours()).await.unwrap(), Some(EdgeRecord { names_left: Some(at(70)), ..ended }));
    assert!(store.forget_edge(&ours(), 2).await.unwrap(), "it is at the revision it ended at");
}

pub async fn records_that_the_names_left_an_address_no_server_holds_until_one_does(
    store: &(impl ServerStore + EdgeStore),
) {
    two_called_in(store).await;
    written(store.start_edge(&edge(&ours(), "srv_1", "srv_2")).await.unwrap());
    let nobody = written(store.choose_edge(&ours(), 1, None, None).await.unwrap());
    let one = server("srv_1");
    let held = written(store.choose_edge(&ours(), 2, Some(&one), None).await.unwrap());
    let again = written(store.choose_edge(&ours(), 3, None, None).await.unwrap());
    let back = "names came back to it since that was read";
    none_left(store, [(&nobody, back), (&held, "nor by one that read it held")]).await;
    assert!(store.edge_names_left(&again, at(70)).await.unwrap());
    let left = EdgeRecord { names_left: Some(at(70)), ..again };
    assert_eq!(store.edge(&ours()).await.unwrap(), Some(left));
    let held = written(store.choose_edge(&ours(), 4, Some(&one), None).await.unwrap());
    assert_eq!((held.names_left, held.revision), (None, 5), "every name is to point there again");
    let nobody = written(store.choose_edge(&ours(), 5, None, None).await.unwrap());
    assert!(store.edge_names_left(&nobody, at(80)).await.unwrap());
    let ended = written(store.end_edge(&ours(), 6, at(90)).await.unwrap());
    assert_eq!(ended.names_left, None, "asked anew of an edge that changed");
}

pub async fn keeps_the_region_of_an_address_made_before_it_was_kept(store: &(impl ServerStore + EdgeStore)) {
    called_in(store, "srv_1", &ours()).await;
    called_in(store, "srv_2", &ours()).await;
    let before = EdgeRecord { region: None, ..edge(&ours(), "srv_1", "srv_2") };
    assert!(!store.edge_made_in(&before, "fsn1").await.unwrap(), "no edge");
    let started = written(store.start_edge(&before).await.unwrap());
    assert_eq!(started.region, None);
    let another = EdgeRecord { address_id: "4712".into(), ..started.clone() };
    assert!(!store.edge_made_in(&another, "ash").await.unwrap(), "another address");
    assert!(store.edge_made_in(&started, "fsn1").await.unwrap());
    assert!(!store.edge_made_in(&started, "ash").await.unwrap(), "an address stays where it was made");
    let kept = EdgeRecord { region: Some("fsn1".into()), ..started };
    assert_eq!(store.edge(&ours()).await.unwrap(), Some(kept));
}

fn servers(ids: &[&str]) -> BTreeSet<ServerId> {
    ids.iter().map(|id| server(id)).collect()
}

pub async fn keeps_where_an_address_may_be_routed_only_as_it_was_read(
    store: &(impl ServerStore + EdgeStore),
) {
    two_called_in(store).await;
    let (first, both) = (servers(&["srv_1"]), servers(&["srv_1", "srv_2"]));
    let unknown = edge(&ours(), "srv_1", "srv_2");
    assert!(!store.edge_routes(&unknown, &first, None).await.unwrap(), "no edge");
    let started = written(store.start_edge(&unknown).await.unwrap());
    let another = EdgeRecord { address_id: "4712".into(), ..started.clone() };
    assert!(!store.edge_routes(&another, &first, None).await.unwrap(), "another address");
    assert!(store.edge_routes(&started, &both, None).await.unwrap(), "nothing was known");
    assert!(!store.edge_routes(&started, &first, None).await.unwrap(), "late: it says more since");
    let kept = EdgeRecord { routes: both, ..started };
    assert_eq!(store.edge(&ours()).await.unwrap(), Some(kept.clone()), "at the revision it was");
    assert_eq!(store.edges().await.unwrap(), [kept]);
}

pub async fn keeps_where_an_address_may_be_routed_as_its_edge_changes(
    store: &(impl ServerStore + EdgeStore),
) {
    two_called_in(store).await;
    let (first, second) = (servers(&["srv_1"]), servers(&["srv_2"]));
    let known = EdgeRecord { routes: first.clone(), ..edge(&ours(), "srv_1", "srv_2") };
    let started = written(store.start_edge(&known).await.unwrap());
    assert_eq!(started.routes, first, "as it is turned on");
    let chosen = written(store.choose_edge(&ours(), 1, Some(&server("srv_2")), None).await.unwrap());
    assert_eq!(chosen.routes, first, "a holder is chosen before the address moves");
    assert!(
        !store.edge_routes(&started, &second, None).await.unwrap(),
        "late: another server holds it since"
    );
    assert!(store.edge_routes(&chosen, &second, None).await.unwrap());
    let ended = written(store.end_edge(&ours(), 2, at(50)).await.unwrap());
    assert_eq!(ended.routes, second, "visitors arrive there until it is given back");
}

/// An edge just turned on, and as a pass has read its address at its holder, which is written.
async fn read_at_its_holder(store: &(impl ServerStore + EdgeStore)) -> (EdgeRecord, EdgeRecord) {
    two_called_in(store).await;
    let (one, first) = (server("srv_1"), servers(&["srv_1"]));
    let known = EdgeRecord { routes: first.clone(), ..edge(&ours(), "srv_1", "srv_2") };
    let started =
        written(store.start_edge(&EdgeRecord { read_at: Some(one.clone()), ..known.clone() }).await.unwrap());
    assert_eq!(started, EdgeRecord { revision: 1, ..known }, "no pass has read an address just made");
    assert!(store.edge_routes(&started, &first, Some(&one)).await.unwrap(), "the routes are as they were");
    let read = EdgeRecord { read_at: Some(one), ..started.clone() };
    (started, read)
}

pub async fn keeps_where_an_address_was_read_only_as_it_was_read(store: &(impl ServerStore + EdgeStore)) {
    let (started, read) = read_at_its_holder(store).await;
    assert_eq!(store.edge(&ours()).await.unwrap(), Some(read.clone()), "at the revision it was");
    let both = servers(&["srv_1", "srv_2"]);
    assert!(!store.edge_routes(&started, &both, None).await.unwrap(), "late: it was read since");
    assert_eq!(store.edges().await.unwrap(), std::slice::from_ref(&read));
    assert!(store.edge_routes(&read, &both, None).await.unwrap(), "a move is about to be asked for");
    let asked = EdgeRecord { routes: both.clone(), read_at: None, ..read };
    let late = EdgeRecord { read_at: Some(server("srv_1")), ..asked.clone() };
    assert!(!store.edge_routes(&late, &both, None).await.unwrap(), "it differs in that alone");
    assert_eq!(store.edge(&ours()).await.unwrap(), Some(asked));
}

pub async fn keeps_where_an_address_was_read_as_its_edge_changes(store: &(impl ServerStore + EdgeStore)) {
    let (_, read) = read_at_its_holder(store).await;
    let chosen = written(store.choose_edge(&ours(), 1, Some(&server("srv_2")), None).await.unwrap());
    assert_eq!(chosen.read_at, read.read_at, "a holder is chosen without a read");
    let ended = written(store.end_edge(&ours(), 2, at(50)).await.unwrap());
    assert_eq!(ended.read_at, read.read_at, "and an edge turned off");
}

pub async fn lists_every_teams_edge(store: &(impl ServerStore + EdgeStore)) {
    for (id, of) in
        [("srv_1", ours()), ("srv_2", ours()), ("srv_8", team("team_b")), ("srv_9", team("team_b"))]
    {
        called_in(store, id, &of).await;
    }
    assert!(store.edges().await.unwrap().is_empty());
    written(store.start_edge(&edge(&ours(), "srv_1", "srv_2")).await.unwrap());
    written(store.start_edge(&edge(&team("team_b"), "srv_9", "srv_8")).await.unwrap());
    let mut teams: Vec<TeamId> = store.edges().await.unwrap().into_iter().map(|e| e.team).collect();
    teams.sort();
    let mut wanted = vec![ours(), team("team_b")];
    wanted.sort();
    assert_eq!(teams, wanted);
}

pub async fn gives_a_teams_lock_back_for_its_next_holder(store: &(impl ServerStore + EdgeStore)) {
    let first = store.lock_edge(&ours()).await.unwrap();
    let theirs = store.lock_edge(&team("team_b")).await.unwrap();
    store.unlock_edge(first).await;
    let again = store.lock_edge(&ours()).await.unwrap();
    store.unlock_edge(again).await;
    store.unlock_edge(theirs).await;
}

/// An address asked for and in no edge is billed: what was asked is there until it is settled, whoever reads it.
pub async fn keeps_what_a_provider_is_asked_until_it_is_settled(store: &(impl ServerStore + EdgeStore)) {
    let asked = |of: &TeamId, label: &str| EdgeAsked {
        team: of.clone(),
        cloud: CloudKind::DigitalOcean,
        label: label.to_owned(),
        at: at(10),
        before: vec!["203.0.113.1".to_owned(), "203.0.113.2".to_owned()],
        made: None,
        told: false,
        giving: Giving::No,
    };
    let (first, second, theirs) =
        (asked(&ours(), "edge-1"), asked(&ours(), "edge-2"), asked(&team("team_other"), "edge-1"));
    for asked in [&theirs, &second, &first] {
        store.ask_address(asked).await.unwrap();
    }
    assert_eq!(store.addresses_asked().await.unwrap(), [first.clone(), second.clone(), theirs.clone()]);
    let made = Some(("203.0.113.3".to_owned(), "203.0.113.3".parse().unwrap()));
    let answered = EdgeAsked { made, told: true, ..first.clone() };
    store.ask_address(&answered).await.unwrap();
    assert_eq!(store.addresses_asked().await.unwrap(), [answered.clone(), second.clone(), theirs.clone()]);
    // Before the provider is asked to take it back, as the account is left, and once it answered; and as it was, where
    // the account is kept after all. A leaving is kept with its own time, by which an account is known to be left.
    for (giving, when) in [(Giving::Asked, 10), (Giving::Left, 20), (Giving::Given, 10), (Giving::No, 10)] {
        let kept = EdgeAsked { giving, at: at(when), ..answered.clone() };
        store.ask_address(&kept).await.unwrap();
        assert_eq!(store.addresses_asked().await.unwrap(), [kept, second.clone(), theirs.clone()]);
    }
    store.address_settled(&first).await.unwrap();
    store.address_settled(&first).await.unwrap();
    assert_eq!(store.addresses_asked().await.unwrap(), [second, theirs], "that one alone");
}

#[macro_export]
macro_rules! edge_store_contract {
    (async $make:expr, $run:path) => {
        mod edge_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(edge_store; async $make, $run;
                starts_one_edge_per_team_at_revision_one,
                starts_no_edge_naming_a_server_that_is_not_an_active_one_of_the_team,
                chooses_a_holder_and_standby_only_at_the_revision_it_read,
                chooses_no_server_as_it_stops_standing_active,
                ends_and_forgets_an_edge_only_at_its_revision,
                records_once_that_the_names_left_an_address_turned_off,
                records_that_the_names_left_an_address_no_server_holds_until_one_does,
                keeps_the_region_of_an_address_made_before_it_was_kept,
                keeps_where_an_address_may_be_routed_only_as_it_was_read,
                keeps_where_an_address_may_be_routed_as_its_edge_changes,
                keeps_where_an_address_was_read_only_as_it_was_read,
                keeps_where_an_address_was_read_as_its_edge_changes,
                lists_every_teams_edge,
                answers_with_the_edge_of_each_of_the_teams_asked_for,
                keeps_what_a_provider_is_asked_until_it_is_settled,
                gives_a_teams_lock_back_for_its_next_holder);
        }
    };
}
