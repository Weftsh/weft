//! The `EdgeStore` and `TellsOfEdges` contract: `weft_testkit::edge_store_contract!(async make(), run)`, of a store that
//! keeps servers too, and the activity log, which it keeps as well. That a second holder of a team's lock waits is each
//! adapter's own test: it needs two at once.

use weft_domain::{AgentReport, CloudKind, EdgeAsked, EdgeRecord, ServerId, Standing, TeamId, Timestamp};
use weft_ports::{ActivityStore, AlertStore, EdgeWritten, ServerStore, TellsOfEdges};

use crate::server_store::{ours, server, team};
use crate::tells_of_servers::{confirmed, said, unwritable, word};

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

async fn called_in(store: &impl ServerStore, id: &str, of: &TeamId) {
    store.seen(&server(id), of, &AgentReport::new("0.1.0", Some(4096)), at(1)).await.unwrap();
}

/// `of`'s edge, held by `holder` with `standby` standing by.
fn edge(of: &TeamId, holder: &str, standby: &str) -> EdgeRecord {
    EdgeRecord {
        team: of.clone(),
        cloud: CloudKind::Hetzner,
        address_id: "4711".into(),
        address: "203.0.113.50".parse().unwrap(),
        region: Some("fsn1".into()),
        holder: Some(server(holder)),
        standby: Some(server(standby)),
        revision: 0,
        since: at(10),
        ending: None,
        names_left: None,
    }
}

fn written(outcome: EdgeWritten) -> EdgeRecord {
    match outcome {
        EdgeWritten::Done(record) => record,
        other => panic!("not written: {other:?}"),
    }
}

/// Each is told in its own word, for a case to read back what was told of what was written.
async fn start<A>(store: &impl TellsOfEdges<A>, log: &A, record: &EdgeRecord) -> EdgeWritten {
    store.start_edge(log, record, &word(10, "turned on")).await.unwrap()
}

async fn choose<A>(
    store: &impl TellsOfEdges<A>,
    log: &A,
    of: &TeamId,
    revision: u64,
    (holder, standby): (Option<&ServerId>, Option<&ServerId>),
) -> EdgeWritten {
    store.choose_edge(log, of, revision, holder, standby, &word(20, "handed over")).await.unwrap()
}

async fn end<A>(store: &impl TellsOfEdges<A>, log: &A, revision: u64) -> EdgeWritten {
    store.end_edge(log, &ours(), revision, at(50), &word(50, "turned off")).await.unwrap()
}

pub async fn starts_one_edge_per_team_at_revision_one<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    called_in(store, "srv_1", &ours()).await;
    called_in(store, "srv_2", &ours()).await;
    assert_eq!(store.edge(&ours()).await.unwrap(), None);
    let started = written(start(store, log, &edge(&ours(), "srv_1", "srv_2")).await);
    assert_eq!(started, EdgeRecord { revision: 1, ..edge(&ours(), "srv_1", "srv_2") });
    assert_eq!(store.edge(&ours()).await.unwrap(), Some(started));
    let again = start(store, log, &edge(&ours(), "srv_2", "srv_1")).await;
    assert_eq!(again, EdgeWritten::Stale, "a team has one edge");
    assert_eq!(store.edge(&team("team_other")).await.unwrap(), None);
    assert_eq!(said(log).await, ["turned on"], "and nothing of the one refused");
}

pub async fn starts_no_edge_naming_a_server_that_is_not_an_active_one_of_the_team<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    called_in(store, "srv_1", &ours()).await;
    called_in(store, "srv_2", &ours()).await;
    called_in(store, "srv_9", &team("team_other")).await;
    let theirs = start(store, log, &edge(&ours(), "srv_1", "srv_9")).await;
    assert_eq!(theirs, EdgeWritten::NotActive(server("srv_9")));
    let unknown = start(store, log, &edge(&ours(), "srv_404", "srv_1")).await;
    assert_eq!(unknown, EdgeWritten::NotActive(server("srv_404")));
    assert!(store.stand(&server("srv_2"), Standing::Active, Standing::Draining, false).await.unwrap());
    let draining = start(store, log, &edge(&ours(), "srv_1", "srv_2")).await;
    assert_eq!(draining, EdgeWritten::NotActive(server("srv_2")));
    assert_eq!(store.edge(&ours()).await.unwrap(), None);
    assert!(said(log).await.is_empty(), "nothing was turned on");
}

pub async fn chooses_a_holder_and_standby_only_at_the_revision_it_read<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    for id in ["srv_1", "srv_2", "srv_3"] {
        called_in(store, id, &ours()).await;
    }
    written(start(store, log, &edge(&ours(), "srv_1", "srv_2")).await);
    let (two, three) = (server("srv_2"), server("srv_3"));
    let chosen = written(choose(store, log, &ours(), 1, (Some(&two), Some(&three))).await);
    assert_eq!(
        (chosen.holder.as_ref(), chosen.standby.as_ref(), chosen.revision),
        (Some(&two), Some(&three), 2)
    );
    assert_eq!(store.edge(&ours()).await.unwrap(), Some(chosen));
    let late = choose(store, log, &ours(), 1, (Some(&three), None)).await;
    assert_eq!(late, EdgeWritten::Stale, "another control plane wrote first");
    let nobody = written(choose(store, log, &ours(), 2, (None, None)).await);
    assert_eq!((nobody.holder, nobody.standby, nobody.revision), (None, None, 3));
    let none = choose(store, log, &team("team_other"), 1, (None, None)).await;
    assert_eq!(none, EdgeWritten::Stale, "a team with no edge");
    assert_eq!(
        said(log).await,
        ["turned on", "handed over", "handed over"],
        "each change written, and no other"
    );
}

pub async fn chooses_no_server_as_it_stops_standing_active<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    for id in ["srv_1", "srv_2", "srv_3"] {
        called_in(store, id, &ours()).await;
    }
    written(start(store, log, &edge(&ours(), "srv_1", "srv_2")).await);
    assert!(store.stand(&server("srv_3"), Standing::Active, Standing::Draining, false).await.unwrap());
    let (one, three) = (server("srv_1"), server("srv_3"));
    let draining = choose(store, log, &ours(), 1, (Some(&one), Some(&three))).await;
    assert_eq!(draining, EdgeWritten::NotActive(three.clone()), "judged against the servers as they stand");
    assert_eq!(store.edge(&ours()).await.unwrap().map(|e| e.revision), Some(1));
    assert!(store.stand(&three, Standing::Draining, Standing::Active, false).await.unwrap());
    written(choose(store, log, &ours(), 1, (Some(&one), Some(&three))).await);
}

pub async fn ends_and_forgets_an_edge_only_at_its_revision<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    called_in(store, "srv_1", &ours()).await;
    called_in(store, "srv_2", &ours()).await;
    written(start(store, log, &edge(&ours(), "srv_1", "srv_2")).await);
    assert_eq!(end(store, log, 7).await, EdgeWritten::Stale);
    let ended = written(end(store, log, 1).await);
    assert_eq!(
        (ended.ending, ended.revision, ended.holder.clone()),
        (Some(at(50)), 2, Some(server("srv_1")))
    );
    let chosen = choose(store, log, &ours(), 2, (Some(&server("srv_2")), None)).await;
    assert_eq!(chosen, EdgeWritten::Stale, "an edge turned off chooses no one");
    assert!(!store.forget_edge(&ours(), 1).await.unwrap(), "not at the revision it read");
    assert_eq!(store.edge(&ours()).await.unwrap(), Some(ended));
    assert!(store.forget_edge(&ours(), 2).await.unwrap());
    assert_eq!(store.edge(&ours()).await.unwrap(), None);
    assert!(!store.forget_edge(&ours(), 2).await.unwrap(), "gone already");
}

pub async fn tells_of_an_edge_turned_off_as_it_is_and_once<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    called_in(store, "srv_1", &ours()).await;
    called_in(store, "srv_2", &ours()).await;
    written(start(store, log, &edge(&ours(), "srv_1", "srv_2")).await);
    assert_eq!(end(store, log, 7).await, EdgeWritten::Stale);
    assert_eq!(said(log).await, ["turned on"], "it is on still");
    written(end(store, log, 1).await);
    let chosen = choose(store, log, &ours(), 2, (Some(&server("srv_2")), None)).await;
    assert_eq!(chosen, EdgeWritten::Stale, "an edge turned off chooses no one");
    assert!(store.forget_edge(&ours(), 2).await.unwrap());
    assert_eq!(
        said(log).await,
        ["turned on", "turned off"],
        "the pass that gives the address back says so itself"
    );
}

/// Where the word cannot be written the edge stays as it was, at its revision, for whoever comes next to change and tell.
pub async fn changes_no_edge_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    confirmed(log).await;
    called_in(store, "srv_1", &ours()).await;
    called_in(store, "srv_2", &ours()).await;
    let (ours, two, lost) = (ours(), server("srv_2"), unwritable(5, "lost"));
    let asked = edge(&ours, "srv_1", "srv_2");
    store.start_edge(log, &asked, &lost).await.unwrap_err();
    assert_eq!(store.edge(&ours).await.unwrap(), None, "not turned on");
    let started = written(start(store, log, &asked).await);
    store.choose_edge(log, &ours, 1, Some(&two), None, &lost).await.unwrap_err();
    store.end_edge(log, &ours, 1, at(50), &lost).await.unwrap_err();
    assert_eq!(store.edge(&ours).await.unwrap(), Some(started), "held as it was, and on");
    written(choose(store, log, &ours, 1, (Some(&two), None)).await);
    written(end(store, log, 2).await);
    assert_eq!(said(log).await, ["turned on", "handed over", "turned off"]);
}

pub async fn records_once_that_the_names_left_an_address_turned_off<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    called_in(store, "srv_1", &ours()).await;
    called_in(store, "srv_2", &ours()).await;
    assert!(!store.edge_names_left(&ours(), "4711", at(20)).await.unwrap(), "no edge");
    written(start(store, log, &edge(&ours(), "srv_1", "srv_2")).await);
    assert!(!store.edge_names_left(&ours(), "4711", at(30)).await.unwrap(), "every name points there");
    let ended = written(end(store, log, 1).await);
    assert_eq!(ended.names_left, None);
    assert!(!store.edge_names_left(&ours(), "4712", at(60)).await.unwrap(), "another address");
    assert!(store.edge_names_left(&ours(), "4711", at(70)).await.unwrap());
    assert!(!store.edge_names_left(&ours(), "4711", at(80)).await.unwrap(), "once");
    assert_eq!(store.edge(&ours()).await.unwrap(), Some(EdgeRecord { names_left: Some(at(70)), ..ended }));
    assert!(store.forget_edge(&ours(), 2).await.unwrap(), "it is at the revision it ended at");
}

pub async fn lists_every_teams_edge<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    for (id, of) in
        [("srv_1", ours()), ("srv_2", ours()), ("srv_8", team("team_b")), ("srv_9", team("team_b"))]
    {
        called_in(store, id, &of).await;
    }
    assert!(store.edges().await.unwrap().is_empty());
    written(start(store, log, &edge(&ours(), "srv_1", "srv_2")).await);
    written(start(store, log, &edge(&team("team_b"), "srv_9", "srv_8")).await);
    let mut teams: Vec<TeamId> = store.edges().await.unwrap().into_iter().map(|e| e.team).collect();
    teams.sort();
    let mut wanted = vec![ours(), team("team_b")];
    wanted.sort();
    assert_eq!(teams, wanted);
}

pub async fn gives_a_teams_lock_back_for_its_next_holder<S, A>((store, _): &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    let first = store.lock_edge(&ours()).await.unwrap();
    let theirs = store.lock_edge(&team("team_b")).await.unwrap();
    store.unlock_edge(first).await;
    let again = store.lock_edge(&ours()).await.unwrap();
    store.unlock_edge(again).await;
    store.unlock_edge(theirs).await;
}

/// An address asked for and in no edge is billed: what was asked is there until it is settled, whoever reads it.
pub async fn keeps_what_a_provider_is_asked_until_it_is_settled<S, A>((store, _): &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    let asked = |of: &TeamId, label: &str| EdgeAsked {
        team: of.clone(),
        cloud: CloudKind::DigitalOcean,
        label: label.to_owned(),
        at: at(10),
        before: vec!["203.0.113.1".to_owned(), "203.0.113.2".to_owned()],
        made: None,
        told: false,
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
    assert_eq!(store.addresses_asked().await.unwrap(), [answered, second.clone(), theirs.clone()]);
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
                tells_of_an_edge_turned_off_as_it_is_and_once,
                changes_no_edge_when_the_word_cannot_be_written,
                records_once_that_the_names_left_an_address_turned_off,
                lists_every_teams_edge,
                keeps_what_a_provider_is_asked_until_it_is_settled,
                gives_a_teams_lock_back_for_its_next_holder);
        }
    };
}
