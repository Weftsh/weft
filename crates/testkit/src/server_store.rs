//! The `ServerStore` contract: `weft_testkit::server_store_contract!((store, guard))`.

use weft_domain::{
    AgentReport, EnvTarget, Placement, ProjectId, ServerId, ServerLabel, Standing, TeamId, Timestamp,
};
use weft_ports::ServerStore;

#[path = "server_store_connections.rs"]
mod connections;
pub use connections::*;

#[path = "server_store_bucket.rs"]
mod bucket;
pub use bucket::*;

#[path = "server_store_lines.rs"]
mod lines;
pub use lines::*;

#[path = "server_store_lists.rs"]
mod lists;
pub use lists::*;

#[path = "server_store_room.rs"]
mod room;
pub use room::*;

#[path = "server_store_spreads.rs"]
mod spreads;
pub use spreads::*;

#[path = "server_store_teams.rs"]
mod teams;
pub use teams::*;

pub(crate) fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

/// The team most cases' servers are; `team("team_b")` is another.
pub(crate) fn ours() -> TeamId {
    team("team_a")
}

pub(crate) fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

pub async fn adds_a_new_server_on_its_first_call(store: &impl ServerStore) {
    store
        .seen(&server("srv_1"), &ours(), &AgentReport::new("0.1.0", Some(2048)), Timestamp::from_millis(5))
        .await
        .unwrap();
    let all = store.list(&ours()).await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].first_seen.as_millis(), all[0].last_seen.as_millis()), (5, 5));
    assert_eq!(all[0].memory_mb, Some(2048));
    assert_eq!(all[0].team, ours());
}

pub async fn keeps_the_first_contact_and_updates_the_rest(store: &impl ServerStore) {
    let report = AgentReport { cpus: Some(4), ..AgentReport::new("0.1.0", Some(2048)) };
    store.seen(&server("srv_1"), &ours(), &report, Timestamp::from_millis(5)).await.unwrap();
    let first = store.list(&ours()).await.unwrap().remove(0);
    assert_eq!((first.memory_mb, first.cpus), (Some(2048), Some(4)));
    assert!(!first.updates_itself, "an agent that says nothing does not");
    assert!(!first.router_down && !first.edge_ready, "nor has a router down, nor can add an edge address");
    assert!(!first.builds_ahead, "nor builds for other servers");
    assert!(!first.plain_processes, "nor runs apps as plain processes");
    let updating = AgentReport {
        updates_itself: true,
        router_down: true,
        edge_ready: true,
        builds_ahead: true,
        plain_processes: true,
        router_key: Some(ROUTER_KEY.to_owned()),
        ..AgentReport::new("0.2.0", None)
    };
    store.seen(&server("srv_1"), &ours(), &updating, Timestamp::from_millis(9)).await.unwrap();
    let record = store.list(&ours()).await.unwrap().remove(0);
    assert_eq!((record.first_seen.as_millis(), record.last_seen.as_millis()), (5, 9));
    assert_eq!((record.agent_version.as_str(), record.memory_mb, record.cpus), ("0.2.0", None, None));
    assert!(record.updates_itself, "as its agent said last");
    assert!(record.router_down && record.edge_ready && record.builds_ahead, "as its agent said last");
    assert!(record.plain_processes, "it runs apps as plain processes, as its agent said last");
    assert_eq!(record.router_key.as_deref(), Some(ROUTER_KEY), "its router's key, as its agent said last");
    store
        .seen(&server("srv_1"), &ours(), &AgentReport::new("0.2.0", None), Timestamp::from_millis(12))
        .await
        .unwrap();
    let record = store.list(&ours()).await.unwrap().remove(0);
    assert!(
        !record.router_down
            && !record.edge_ready
            && !record.builds_ahead
            && !record.plain_processes
            && record.router_key.is_none(),
        "an agent that stops saying so takes it back"
    );
}

/// A router key as an agent reports it (decision 0167).
const ROUTER_KEY: &str = "ed25519:0f0e0d0c0b0a09080706050403020100f0e0d0c0b0a090807060504030201000";

/// Where a server is reached is what its agent said last: an agent that moved says so, and one that cannot
/// tell any more leaves none (DNS then points nothing at it, decision 0050).
/// The same for the edge address its router passes for (decision 0086): a server that says it no more is not taken to.
pub async fn keeps_the_address_its_agent_said_last(store: &impl ServerStore) {
    for (at, own, edge) in [
        (5, Some("203.0.113.7"), None),
        (6, Some("2001:db8::7"), Some("95.217.0.50")),
        (7, Some("2001:db8::7"), Some("2001:db8::50")),
        (8, None, None),
    ] {
        let [address, edge_address] = [own, edge].map(|said| said.map(|a| a.parse().unwrap()));
        let report = AgentReport { address, edge_address, ..AgentReport::new("0.1.0", None) };
        store.seen(&server("srv_1"), &ours(), &report, Timestamp::from_millis(at)).await.unwrap();
        let kept = store.list(&ours()).await.unwrap().remove(0);
        assert_eq!((kept.address, kept.edge_address), (address, edge_address));
    }
}

pub async fn lists_servers_by_id(store: &impl ServerStore) {
    for id in ["srv_b", "srv_a", "srv_c"] {
        store
            .seen(&server(id), &ours(), &AgentReport::new("0.1.0", None), Timestamp::from_millis(1))
            .await
            .unwrap();
    }
    let ids: Vec<String> = store.list(&ours()).await.unwrap().iter().map(|r| r.id.to_string()).collect();
    assert_eq!(ids, ["srv_a", "srv_b", "srv_c"]);
}

pub async fn lists_every_teams_servers_that_called_in_lately(store: &impl ServerStore) {
    let call = |id: &'static str, of: &'static str, version: &'static str, at: u64| async move {
        let report = AgentReport::new(version, None);
        store.seen(&server(id), &team(of), &report, Timestamp::from_millis(at)).await.unwrap();
    };
    call("srv_b", "team_b", "1.3.0", 9_000).await;
    call("srv_a", "team_a", "1.4.0", 8_000).await;
    call("srv_quiet", "team_a", "1.3.0", 1_000).await;
    assert!(store.bury(&server("srv_gone"), &ours(), Timestamp::from_millis(9_000)).await.unwrap());
    let fleet = store.fleet(Timestamp::from_millis(5_000)).await.unwrap();
    let seen: Vec<(String, String)> =
        fleet.iter().map(|r| (r.id.to_string(), r.agent_version.clone())).collect();
    assert_eq!(seen, [("srv_a".into(), "1.4.0".into()), ("srv_b".into(), "1.3.0".into())]);
}

fn placement(project: &str, environment: EnvTarget, on: &str, at: u64) -> Placement {
    Placement {
        project: ProjectId::parse(project).unwrap(),
        environment,
        server: server(on),
        memory_mb: 512,
        placed_at: Timestamp::from_millis(at),
    }
}

/// Two servers that both read an app as unplaced each try to place it on themselves (`Placement.tla`): the
/// first placement stays, and the second is told which one won.
pub async fn keeps_the_first_placement_of_an_app_and_says_which_won(store: &impl ServerStore) {
    let first = placement("prj_1", EnvTarget::Production, "srv_a", 1);
    assert_eq!(store.place(first.clone()).await.unwrap(), Some(first.clone()));
    let late = placement("prj_1", EnvTarget::Production, "srv_b", 2);
    assert_eq!(store.place(late).await.unwrap(), Some(first.clone()), "the first placement stays");
    let preview = placement("prj_1", EnvTarget::Preview, "srv_b", 3);
    let previews = store.place(preview.clone()).await.unwrap();
    assert_eq!(previews, Some(preview.clone()), "previews are an app of their own");
    let other = placement("prj_0", EnvTarget::Production, "srv_b", 4);
    store.place(other.clone()).await.unwrap();
    let all = [other.clone(), preview.clone(), first.clone()];
    assert_eq!(store.placements().await.unwrap(), all, "by project, then environment");
    let asked = [ProjectId::parse("prj_1").unwrap(), ProjectId::parse("prj_9").unwrap()];
    assert_eq!(store.placements_of(&asked).await.unwrap(), [preview, first], "only those asked for");
    assert_eq!(store.placements_of(&[]).await.unwrap(), []);
}

async fn seen(store: &impl ServerStore, id: &str) {
    store
        .seen(&server(id), &ours(), &AgentReport::new("0.1.0", Some(1024)), Timestamp::from_millis(1))
        .await
        .unwrap();
}

/// `Autoscaler.tla`'s `Place`: an app is placed only on a server that stands active, so a placement and a
/// drain that meet never leave an app on a server on its way out.
pub async fn places_nothing_on_a_server_that_does_not_stand_active(store: &impl ServerStore) {
    seen(store, "srv_a").await;
    seen(store, "srv_b").await;
    assert!(store.stand(&server("srv_a"), Standing::Active, Standing::Draining, true).await.unwrap());
    let refused = store.place(placement("prj_1", EnvTarget::Production, "srv_a", 1)).await.unwrap();
    assert_eq!(refused, None);
    assert!(store.placements().await.unwrap().is_empty());
    seen(store, "srv_a").await;
    assert_eq!(
        store.list(&ours()).await.unwrap()[0].standing,
        Standing::Draining,
        "an agent's call changes nothing"
    );
}

/// The re-checks of `Autoscaler.tla`'s `Valid` for drain and undrain: drain only an active server, and only
/// while another stays active; undrain only a draining one.
pub async fn drains_and_undrains_only_as_the_autoscaler_model_allows(store: &impl ServerStore) {
    seen(store, "srv_a").await;
    seen(store, "srv_b").await;
    let (a, b) = (server("srv_a"), server("srv_b"));
    assert!(!store.stand(&a, Standing::Draining, Standing::Active, false).await.unwrap(), "not draining");
    assert!(store.stand(&a, Standing::Active, Standing::Draining, true).await.unwrap());
    assert!(
        !store.stand(&b, Standing::Active, Standing::Draining, true).await.unwrap(),
        "the last active one"
    );
    assert!(store.stand(&a, Standing::Draining, Standing::Active, false).await.unwrap(), "put back to work");
    let standings: Vec<Standing> = store.list(&ours()).await.unwrap().iter().map(|r| r.standing).collect();
    assert_eq!(standings, [Standing::Active, Standing::Active]);
}

/// Each team's pool keeps one server active of its own: another team's active server does not count.
pub async fn keeps_one_server_active_in_each_teams_pool(store: &impl ServerStore) {
    seen(store, "srv_a").await;
    store
        .seen(
            &server("srv_b"),
            &team("team_b"),
            &AgentReport::new("0.1.0", Some(1024)),
            Timestamp::from_millis(1),
        )
        .await
        .unwrap();
    let a = server("srv_a");
    assert!(
        !store.stand(&a, Standing::Active, Standing::Draining, true).await.unwrap(),
        "its team's last one"
    );
    seen(store, "srv_c").await;
    assert!(store.stand(&a, Standing::Active, Standing::Draining, true).await.unwrap());
}

/// And for destroy: retire only a draining server on which no app is placed.
pub async fn retires_only_a_draining_server_that_runs_no_apps(store: &impl ServerStore) {
    seen(store, "srv_a").await;
    seen(store, "srv_b").await;
    let (a, b) = (server("srv_a"), server("srv_b"));
    assert!(!store.retire(&b).await.unwrap(), "an active server is not retired");
    store.place(placement("prj_1", EnvTarget::Production, "srv_b", 1)).await.unwrap();
    store.stand(&b, Standing::Active, Standing::Draining, false).await.unwrap();
    assert!(!store.retire(&b).await.unwrap(), "an app is placed on it");
    store.stand(&a, Standing::Active, Standing::Draining, false).await.unwrap();
    assert!(store.retire(&a).await.unwrap());
    let standings: Vec<Standing> = store.list(&ours()).await.unwrap().iter().map(|r| r.standing).collect();
    assert_eq!(standings, [Standing::Retired, Standing::Draining]);
}

/// Giving up on a server whose agent never called in: a retired record, only where there is none, which an agent
/// calling in afterwards does not bring back to active.
pub async fn buries_only_a_server_with_no_record(store: &impl ServerStore) {
    seen(store, "srv_called").await;
    let (called, quiet) = (server("srv_called"), server("srv_quiet"));
    assert!(
        !store.bury(&called, &ours(), Timestamp::from_millis(5_000)).await.unwrap(),
        "its agent called in first"
    );
    assert!(store.bury(&quiet, &ours(), Timestamp::from_millis(5_000)).await.unwrap());
    assert!(!store.bury(&quiet, &ours(), Timestamp::from_millis(6_000)).await.unwrap(), "once");
    store
        .seen(&quiet, &ours(), &AgentReport::new("0.1.0", Some(2048)), Timestamp::from_millis(7_000))
        .await
        .unwrap();
    let standings: Vec<(String, Standing)> =
        store.list(&ours()).await.unwrap().iter().map(|r| (r.id.to_string(), r.standing)).collect();
    assert_eq!(
        standings,
        [("srv_called".to_owned(), Standing::Active), ("srv_quiet".to_owned(), Standing::Retired)],
        "a late call does not bring a buried server back"
    );
    let buried = server("srv_buried");
    assert!(store.bury(&buried, &team("team_b"), Timestamp::from_millis(5_000)).await.unwrap());
    assert!(store.list(&team("team_b")).await.unwrap().iter().any(|r| r.id == buried));
    let placed = store.place(placement("prj_1", EnvTarget::Production, "srv_quiet", 8)).await.unwrap();
    assert_eq!(placed, None, "nothing is placed on it");
}

/// A server takes everything until it is labelled, and keeps its labels however often its agent calls.
/// The record a buried server gets is its team's.
pub async fn keeps_a_servers_labels_through_its_agents_calls(store: &impl ServerStore) {
    seen(store, "srv_a").await;
    assert_eq!(store.list(&ours()).await.unwrap()[0].labels, ServerLabel::every());
    let previews = ServerLabel::parse_set("preview").unwrap();
    assert!(store.label(&ours(), &server("srv_a"), previews.clone()).await.unwrap());
    seen(store, "srv_a").await;
    assert_eq!(store.list(&ours()).await.unwrap()[0].labels, previews);
    assert!(!store.label(&ours(), &server("srv_never"), previews).await.unwrap(), "no such server");
}

/// Whether a server is retired, its key's last word: drained and retired, or buried, it is; active, draining or
/// never heard of, it is not.
pub async fn says_which_servers_are_retired(store: &impl ServerStore) {
    seen(store, "srv_a").await;
    seen(store, "srv_b").await;
    let (a, b, quiet, unknown) =
        (server("srv_a"), server("srv_b"), server("srv_quiet"), server("srv_unknown"));
    store.stand(&a, Standing::Active, Standing::Draining, false).await.unwrap();
    assert!(!store.retired(&a).await.unwrap(), "draining is not retired");
    assert!(store.retire(&a).await.unwrap());
    store.bury(&quiet, &ours(), Timestamp::from_millis(5_000)).await.unwrap();
    let said = [
        store.retired(&a).await.unwrap(),
        store.retired(&b).await.unwrap(),
        store.retired(&quiet).await.unwrap(),
        store.retired(&unknown).await.unwrap(),
    ];
    assert_eq!(said, [true, false, true, false]);
}

#[macro_export]
macro_rules! server_store_contract {
    (async $make:expr, $run:path) => {
        mod server_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(server_store; async $make, $run; adds_a_new_server_on_its_first_call,
                keeps_each_server_its_teams_and_refuses_another_teams_agent,
                keeps_the_first_contact_and_updates_the_rest,
                keeps_the_address_its_agent_said_last,
                lists_servers_by_id, keeps_what_its_router_runs_as_its_agent_said_last,
                lists_every_teams_servers_that_called_in_lately, lists_the_servers_of_the_teams_asked_for,
                keeps_connections_until_asked_for, says_which_servers_of_the_teams_asked_for_are_connected,
                forgets_a_connection_for_its_own_team_alone,
                connects_no_server_past_what_its_team_may_hold,
                pins_the_host_key_a_server_first_presented,
                swaps_a_key_only_from_the_one_it_holds,
                rotates_revokes_and_makes_a_key_anew_by_compare_and_set, a_key_stored_where_none_was_held_counts_afresh,
                keeps_the_first_placement_of_an_app_and_says_which_won,
                lists_the_placements_on_a_teams_own_servers_alone,
                places_nothing_on_a_server_that_does_not_stand_active,
                places_an_app_only_where_its_server_has_room, places_any_app_where_its_server_has_not_said_its_memory,
                keeps_a_placement_however_full_its_server_is, places_regardless_of_room_only_on_an_active_server,
                drains_and_undrains_only_as_the_autoscaler_model_allows,
                keeps_one_server_active_in_each_teams_pool,
                retires_only_a_draining_server_that_runs_no_apps,
                buries_only_a_server_with_no_record,
                says_which_servers_are_retired,
                says_whose_each_server_is, says_of_one_call_alone_that_it_was_a_servers_first,
                says_first_to_one_of_many_calls_at_once,
                keeps_a_servers_labels_through_its_agents_calls,
                takes_lines_from_no_server_until_its_team_switches_it_on,
                switches_lines_for_a_servers_own_team_alone,
                takes_no_lines_from_a_retired_server, takes_no_lines_from_a_buried_server,
                keeps_when_the_bucket_stopped_answering_a_server_until_its_agent_stops_saying_so,
                takes_text_whatever_a_program_put_in_it, keeps_since_when_a_server_says_where_it_is,
                keeps_whether_its_agent_takes_memory_figures_as_it_said_last,
                keeps_whether_its_agent_runs_services_as_it_said_last,
                keeps_whether_its_agent_takes_spreads_as_it_said_last, keeps_its_processors_kind_as_its_agent_said_last);
        }
    };
    ($make:expr) => {
        mod server_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(server_store; sync $make; adds_a_new_server_on_its_first_call,
                keeps_each_server_its_teams_and_refuses_another_teams_agent,
                keeps_the_first_contact_and_updates_the_rest,
                keeps_the_address_its_agent_said_last,
                lists_servers_by_id, keeps_what_its_router_runs_as_its_agent_said_last,
                lists_every_teams_servers_that_called_in_lately, lists_the_servers_of_the_teams_asked_for,
                keeps_connections_until_asked_for, says_which_servers_of_the_teams_asked_for_are_connected,
                forgets_a_connection_for_its_own_team_alone,
                connects_no_server_past_what_its_team_may_hold,
                pins_the_host_key_a_server_first_presented,
                swaps_a_key_only_from_the_one_it_holds,
                rotates_revokes_and_makes_a_key_anew_by_compare_and_set, a_key_stored_where_none_was_held_counts_afresh,
                keeps_the_first_placement_of_an_app_and_says_which_won,
                lists_the_placements_on_a_teams_own_servers_alone,
                places_nothing_on_a_server_that_does_not_stand_active,
                places_an_app_only_where_its_server_has_room, places_any_app_where_its_server_has_not_said_its_memory,
                keeps_a_placement_however_full_its_server_is, places_regardless_of_room_only_on_an_active_server,
                drains_and_undrains_only_as_the_autoscaler_model_allows,
                keeps_one_server_active_in_each_teams_pool,
                retires_only_a_draining_server_that_runs_no_apps,
                buries_only_a_server_with_no_record,
                says_which_servers_are_retired,
                says_whose_each_server_is, says_of_one_call_alone_that_it_was_a_servers_first,
                says_first_to_one_of_many_calls_at_once,
                keeps_a_servers_labels_through_its_agents_calls,
                takes_lines_from_no_server_until_its_team_switches_it_on,
                switches_lines_for_a_servers_own_team_alone,
                takes_no_lines_from_a_retired_server, takes_no_lines_from_a_buried_server,
                keeps_when_the_bucket_stopped_answering_a_server_until_its_agent_stops_saying_so,
                takes_text_whatever_a_program_put_in_it, keeps_since_when_a_server_says_where_it_is,
                keeps_whether_its_agent_takes_memory_figures_as_it_said_last,
                keeps_whether_its_agent_runs_services_as_it_said_last,
                keeps_whether_its_agent_takes_spreads_as_it_said_last, keeps_its_processors_kind_as_its_agent_said_last);
        }
    };
}
