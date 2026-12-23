//! The `MoveStore` contract: `weft_testkit::move_store_contract!((store, guard))`, for a store that keeps servers
//! and placements too.

use weft_domain::{
    AgentReport, EnvTarget, Move, MoveCause, MoveEvent, MoveId, MovePhase, Placement, ProjectId, ServerLabel,
    Standing, TeamId, Timestamp,
};
use weft_ports::{MoveStore, ServerStore};

use crate::server_store::{ours, server, team};

#[path = "move_store_even.rs"]
mod even;
#[path = "move_store_failover.rs"]
mod failover;
pub use even::*;
pub use failover::*;

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

fn id(text: &str) -> MoveId {
    MoveId::parse(text).unwrap()
}

/// `project`'s production, moving from `from` to `to`, booked at `ms`.
pub(crate) fn booking(name: &str, project: &str, from: &str, to: &str, ms: u64) -> Move {
    Move {
        id: id(name),
        team: ours(),
        project: ProjectId::parse(project).unwrap(),
        environment: EnvTarget::Production,
        from: server(from),
        to: server(to),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: at(ms),
        changed_at: at(ms),
        names_at: None,
        why: None,
    }
}

async fn called_in(store: &impl ServerStore, id: &str, of: &TeamId) {
    store.seen(&server(id), of, &AgentReport::new("0.1.0", Some(4096)), at(1)).await.unwrap();
}

async fn placed(store: &impl ServerStore, project: &str, on: &str) {
    let placement = Placement {
        project: ProjectId::parse(project).unwrap(),
        environment: EnvTarget::Production,
        server: server(on),
        memory_mb: 512,
        placed_at: at(2),
    };
    assert!(store.place(placement).await.unwrap().is_some_and(|p| p.server == server(on)));
}

/// Three servers of ours, `shop` placed on srv_1 and `blog` on srv_3.
async fn pool(store: &(impl ServerStore + MoveStore)) {
    for id in ["srv_1", "srv_2", "srv_3"] {
        called_in(store, id, &ours()).await;
    }
    placed(store, "shop", "srv_1").await;
    placed(store, "blog", "srv_3").await;
}

async fn phase(store: &impl MoveStore, name: &str) -> MovePhase {
    store.find_move(&id(name)).await.unwrap().map_or(MovePhase::None, |m| m.phase)
}

async fn where_is(store: &impl ServerStore, project: &str) -> String {
    let all = store.placements().await.unwrap();
    all.iter().find(|p| p.project.as_str() == project).map(|p| p.server.to_string()).unwrap_or_default()
}

pub async fn books_a_move_only_of_an_app_placed_where_it_leaves(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    assert!(
        !store.book(booking("mov_0", "shop", "srv_3", "srv_2", 5)).await.unwrap(),
        "shop is not on srv_3"
    );
    assert!(
        !store.book(booking("mov_0", "docs", "srv_1", "srv_2", 5)).await.unwrap(),
        "docs is placed nowhere"
    );
    assert!(store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap());
    let moving = store.moving().await.unwrap();
    assert_eq!(moving.len(), 1);
    assert_eq!(
        (moving[0].id.as_str(), moving[0].phase, moving[0].memory_mb),
        ("mov_1", MovePhase::Booked, 512)
    );
    assert_eq!(where_is(store, "shop").await, "srv_1", "booked, still placed where it was");
}

/// One move of an app at a time, and a server leaves or takes one app at a time.
pub async fn books_one_move_of_an_app_and_one_per_server_at_a_time(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    called_in(store, "srv_4", &ours()).await;
    assert!(store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap());
    assert!(!store.book(booking("mov_2", "shop", "srv_1", "srv_4", 6)).await.unwrap(), "shop is moving");
    assert!(!store.book(booking("mov_2", "blog", "srv_3", "srv_2", 6)).await.unwrap(), "srv_2 takes shop");
    assert!(!store.book(booking("mov_2", "blog", "srv_3", "srv_1", 6)).await.unwrap(), "srv_1 leaves shop");
    assert!(store.book(booking("mov_2", "blog", "srv_3", "srv_4", 6)).await.unwrap(), "two other servers");
    assert!(store.advance(&id("mov_1"), MoveEvent::Cancel, at(7), Some("the build failed")).await.unwrap());
    assert!(store.book(booking("mov_3", "shop", "srv_1", "srv_2", 8)).await.unwrap(), "booked again");
    let ids: Vec<String> = store.moving().await.unwrap().iter().map(|m| m.id.to_string()).collect();
    assert_eq!(ids, ["mov_2", "mov_3"], "in flight, oldest booking first");
}

/// A server leaves or takes the next app once the last runs on its target, while it still forwards for it.
pub async fn books_the_next_move_once_the_last_app_runs_on_its_target(
    store: &(impl ServerStore + MoveStore),
) {
    pool(store).await;
    placed(store, "docs", "srv_1").await;
    store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap();
    for (event, ms) in [(MoveEvent::Stage, 6), (MoveEvent::Switch, 7)] {
        assert!(!store.book(booking("mov_2", "docs", "srv_1", "srv_2", ms)).await.unwrap(), "{event:?}");
        store.advance(&id("mov_1"), event, at(ms), None).await.unwrap();
    }
    assert!(
        !store.book(booking("mov_2", "docs", "srv_1", "srv_2", 8)).await.unwrap(),
        "shop is not running yet"
    );
    store.advance(&id("mov_1"), MoveEvent::Start, at(8), None).await.unwrap();
    assert!(store.book(booking("mov_2", "docs", "srv_1", "srv_2", 9)).await.unwrap(), "shop runs on srv_2");
    let ids: Vec<String> = store.moving().await.unwrap().iter().map(|m| m.id.to_string()).collect();
    assert_eq!(ids, ["mov_1", "mov_2"], "srv_1 forwards for shop as it hands docs over");
}

/// Never onto a server that takes no new apps, one that never called in, or another team's.
pub async fn books_onto_an_active_server_of_the_moves_team_alone(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    called_in(store, "srv_theirs", &team("team_b")).await;
    assert!(!store.book(booking("mov_1", "shop", "srv_1", "srv_theirs", 5)).await.unwrap(), "another team's");
    assert!(
        !store.book(booking("mov_1", "shop", "srv_1", "srv_unknown", 5)).await.unwrap(),
        "never called in"
    );
    store.stand(&server("srv_2"), Standing::Active, Standing::Draining, true).await.unwrap();
    assert!(!store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap(), "draining");
    assert!(store.moving().await.unwrap().is_empty());
}

/// Never onto a server that is not labelled for the app, as its labels stand when the move is booked: they may have
/// changed since whoever books it looked (`specs/tla/Autoscaler.tla`).
pub async fn books_onto_a_server_labelled_for_the_app_alone(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    let previews = Placement {
        project: ProjectId::parse("shop").unwrap(),
        environment: EnvTarget::Preview,
        server: server("srv_1"),
        memory_mb: 256,
        placed_at: at(2),
    };
    store.place(previews).await.unwrap();
    let taken = [
        ("build", [false, false]),
        ("preview", [false, true]),
        ("prod", [true, false]),
        ("prod,preview,build", [true, true]),
    ];
    for (labels, takes) in taken {
        let labelled = ServerLabel::parse_set(labels).unwrap();
        assert!(store.label(&ours(), &server("srv_2"), labelled).await.unwrap());
        for (environment, takes) in [EnvTarget::Production, EnvTarget::Preview].into_iter().zip(takes) {
            let name = format!("mov_{}_{}", labels.replace(',', "_"), environment.as_str());
            let moving = Move { environment, ..booking(&name, "shop", "srv_1", "srv_2", 5) };
            assert_eq!(store.book(moving).await.unwrap(), takes, "{environment:?} onto {labels}");
            // Out of the next one's way.
            assert_eq!(store.advance(&id(&name), MoveEvent::Cancel, at(6), None).await.unwrap(), takes);
        }
    }
}

pub async fn advances_only_as_the_table_allows(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap();
    let steps = [
        (MoveEvent::Switch, false, "not staged yet"),
        (MoveEvent::Book, false, "booking is book's"),
        (MoveEvent::Stage, true, "staged"),
        (MoveEvent::Stage, false, "staged once"),
        (MoveEvent::End, false, "not started"),
        (MoveEvent::Cancel, true, "cancelled"),
        (MoveEvent::Switch, false, "cancelled: a late report switches nothing"),
    ];
    for (event, allowed, why) in steps {
        assert_eq!(store.advance(&id("mov_1"), event, at(9), None).await.unwrap(), allowed, "{why}");
    }
    assert_eq!(where_is(store, "shop").await, "srv_1");
    assert!(!store.advance(&id("mov_9"), MoveEvent::Stage, at(9), None).await.unwrap(), "no such move");
}

pub async fn records_why_a_move_was_cancelled(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap();
    store.advance(&id("mov_1"), MoveEvent::Stage, at(6), None).await.unwrap();
    let said = Some("srv_2 stopped calling in");
    assert!(store.advance(&id("mov_1"), MoveEvent::Cancel, at(10), said).await.unwrap());
    let cancelled = store.find_move(&id("mov_1")).await.unwrap().unwrap();
    assert_eq!(
        (cancelled.phase, cancelled.why.as_deref(), cancelled.changed_at),
        (MovePhase::Cancelled, said, at(10))
    );
    assert!(store.moving().await.unwrap().is_empty(), "over");
}

/// The switch moves the placement in the same step, and the move goes on to its end.
pub async fn switches_the_placement_with_the_move_in_one_step(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap();
    store.advance(&id("mov_1"), MoveEvent::Stage, at(6), None).await.unwrap();
    assert!(store.advance(&id("mov_1"), MoveEvent::Switch, at(7), None).await.unwrap());
    assert!(
        !store.advance(&id("mov_1"), MoveEvent::Cancel, at(8), Some("too late")).await.unwrap(),
        "switched"
    );
    let shop = store.placements().await.unwrap().into_iter().find(|p| p.project.as_str() == "shop").unwrap();
    assert_eq!((shop.server.as_str(), shop.memory_mb, shop.placed_at), ("srv_2", 512, at(7)));
    assert!(store.advance(&id("mov_1"), MoveEvent::Start, at(8), None).await.unwrap());
    assert!(store.advance(&id("mov_1"), MoveEvent::End, at(9), None).await.unwrap());
    assert_eq!(phase(store, "mov_1").await, MovePhase::Done);
    assert!(store.moving().await.unwrap().is_empty(), "over");
    assert_eq!(where_is(store, "shop").await, "srv_2");
}

pub async fn records_when_the_names_moved_once(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap();
    assert!(store.names_moved(&id("mov_1"), at(60_000)).await.unwrap());
    assert!(!store.names_moved(&id("mov_1"), at(90_000)).await.unwrap(), "the first time is kept");
    let moved = store.find_move(&id("mov_1")).await.unwrap().unwrap();
    assert_eq!(moved.names_at, Some(at(60_000)));
}

/// The server an app left keeps forwarding until its move is over: it is not retired before.
pub async fn retires_no_server_a_move_in_flight_leaves_or_takes(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    store.stand(&server("srv_1"), Standing::Active, Standing::Draining, true).await.unwrap();
    store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap();
    store.advance(&id("mov_1"), MoveEvent::Stage, at(6), None).await.unwrap();
    store.advance(&id("mov_1"), MoveEvent::Switch, at(7), None).await.unwrap();
    assert!(!store.retire(&server("srv_1")).await.unwrap(), "it still forwards");
    store.advance(&id("mov_1"), MoveEvent::Start, at(8), None).await.unwrap();
    assert!(!store.retire(&server("srv_1")).await.unwrap(), "it still forwards");
    store.advance(&id("mov_1"), MoveEvent::End, at(9), None).await.unwrap();
    assert!(store.retire(&server("srv_1")).await.unwrap(), "the window has passed");
}

/// Every move booked off a server, over or not, newest first: the newest says who drains it between two of its
/// moves, and those that are over which productions it still forwards for.
pub async fn lists_the_moves_off_a_server_over_or_not_newest_first(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    placed(store, "docs", "srv_1").await;
    assert!(store.moves_off(&server("srv_1")).await.unwrap().is_empty(), "nothing moved off it yet");
    store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap();
    for (event, ms) in
        [(MoveEvent::Stage, 6), (MoveEvent::Switch, 7), (MoveEvent::Start, 8), (MoveEvent::End, 9)]
    {
        store.advance(&id("mov_1"), event, at(ms), None).await.unwrap();
    }
    let off = store.moves_off(&server("srv_1")).await.unwrap();
    assert_eq!(off.iter().map(|m| m.phase).collect::<Vec<_>>(), [MovePhase::Done], "over, and still listed");
    store.book(booking("mov_2", "docs", "srv_1", "srv_3", 10)).await.unwrap();
    let off = store.moves_off(&server("srv_1")).await.unwrap();
    assert_eq!(
        off.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        ["mov_2", "mov_1"],
        "newest booking first"
    );
    assert!(store.moves_off(&server("srv_2")).await.unwrap().is_empty(), "moves onto it are not off it");
}

/// The last move of each of `projects`' productions off each of `servers`: its id and phase.
async fn last(store: &impl MoveStore, servers: &[&str], projects: &[&str]) -> Vec<(String, MovePhase)> {
    let servers: Vec<_> = servers.iter().map(|id| server(id)).collect();
    let projects: Vec<_> = projects.iter().map(|id| ProjectId::parse(id).unwrap()).collect();
    let found = store.last_off(&servers, &projects).await.unwrap();
    found.into_iter().map(|m| (m.id.to_string(), m.phase)).collect()
}

/// What a server's routing table reads (decision 0162): one team's moves in flight.
pub async fn lists_a_teams_moves_in_flight_and_no_other_teams(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap();
    store.advance(&id("mov_1"), MoveEvent::Cancel, at(6), Some("not yet")).await.unwrap();
    store.book(booking("mov_2", "shop", "srv_1", "srv_2", 7)).await.unwrap();
    let ours = store.moving_in(&ours()).await.unwrap();
    assert_eq!(ours.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["mov_2"], "in flight");
    assert!(store.moving_in(&team("another")).await.unwrap().is_empty(), "no team is shown another's");
}

/// And the newest move of each production asked about off each server asked about.
pub async fn finds_the_last_move_of_each_production_off_a_server(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    placed(store, "docs", "srv_1").await;
    assert!(last(store, &["srv_1"], &["shop", "docs"]).await.is_empty(), "nothing moved off it yet");
    store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap();
    store.advance(&id("mov_1"), MoveEvent::Cancel, at(6), Some("not yet")).await.unwrap();
    store.book(booking("mov_2", "shop", "srv_1", "srv_2", 7)).await.unwrap();
    let booked = [("mov_2".to_owned(), MovePhase::Booked)];
    assert_eq!(last(store, &["srv_1"], &["shop"]).await, booked, "the newest alone");
    store.advance(&id("mov_2"), MoveEvent::Cancel, at(8), None).await.unwrap();
    store.book(booking("mov_3", "docs", "srv_1", "srv_3", 9)).await.unwrap();
    assert_eq!(
        last(store, &["srv_1", "srv_2"], &["shop", "docs"]).await,
        [("mov_3".to_owned(), MovePhase::Booked), ("mov_2".to_owned(), MovePhase::Cancelled)],
        "by server, then project"
    );
    assert!(last(store, &["srv_1"], &["blog"]).await.is_empty());
    assert!(last(store, &["srv_2"], &["shop"]).await.is_empty(), "a move onto it is not off it");
}

pub async fn takes_text_whatever_a_program_put_in_it(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    assert!(store.book(booking("mov_1", "shop", "srv_1", "srv_2", 3)).await.unwrap());
    store.advance(&id("mov_1"), MoveEvent::Cancel, at(4), Some(crate::HOSTILE)).await.unwrap();
    let kept = store.find_move(&id("mov_1")).await.unwrap().and_then(|moved| moved.why);
    assert_eq!(kept.as_deref(), Some(crate::HOSTILE_KEPT));
}

#[macro_export]
macro_rules! move_store_contract {
    (async $make:expr, $run:path) => {
        mod move_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(move_store; async $make, $run;
                books_a_move_only_of_an_app_placed_where_it_leaves,
                books_one_move_of_an_app_and_one_per_server_at_a_time,
                books_the_next_move_once_the_last_app_runs_on_its_target,
                books_onto_an_active_server_of_the_moves_team_alone,
                books_onto_a_server_labelled_for_the_app_alone,
                advances_only_as_the_table_allows, takes_text_whatever_a_program_put_in_it,
                records_why_a_move_was_cancelled, switches_the_placement_with_the_move_in_one_step,
                records_when_the_names_moved_once, retires_no_server_a_move_in_flight_leaves_or_takes,
                lists_the_moves_off_a_server_over_or_not_newest_first,
                lists_a_teams_moves_in_flight_and_no_other_teams,
                finds_the_last_move_of_each_production_off_a_server,
                books_a_move_that_evens_out_while_the_pool_is_as_seen,
                books_no_move_that_evens_out_once_a_server_changed,
                books_a_move_that_evens_out_beside_what_spreads_set_aside,
                books_no_move_that_evens_out_while_the_team_has_one_under_way,
                books_no_move_that_evens_out_of_an_app_that_rests,
                of_two_control_planes_that_even_out_at_once_one_books,
                finds_the_last_move_of_an_app_over_or_not,
                fails_an_app_over_from_a_quiet_server_once,
                fails_over_only_from_a_server_whose_agent_is_quiet,
                fails_over_onto_a_calling_active_server_of_the_same_team_alone,
                fails_over_onto_room_left_beside_a_servers_apps_and_bookings,
                a_server_that_has_not_said_its_memory_has_room_for_any_app,
                fails_over_no_app_while_a_move_of_it_holds_room,
                fails_over_an_app_whose_move_switched_onto_the_failed_server_and_ends_it,
                fails_over_an_app_whose_move_already_runs_where_it_failed,
                fails_over_an_app_leaving_its_finished_move_as_it_was,
                of_two_apps_failing_over_onto_room_for_one_one_lands);
        }
    };
    ($make:expr) => {
        mod move_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(move_store; sync $make;
                books_a_move_only_of_an_app_placed_where_it_leaves,
                books_one_move_of_an_app_and_one_per_server_at_a_time,
                books_the_next_move_once_the_last_app_runs_on_its_target,
                books_onto_an_active_server_of_the_moves_team_alone,
                books_onto_a_server_labelled_for_the_app_alone,
                advances_only_as_the_table_allows, takes_text_whatever_a_program_put_in_it,
                records_why_a_move_was_cancelled, switches_the_placement_with_the_move_in_one_step,
                records_when_the_names_moved_once, retires_no_server_a_move_in_flight_leaves_or_takes,
                lists_the_moves_off_a_server_over_or_not_newest_first,
                lists_a_teams_moves_in_flight_and_no_other_teams,
                finds_the_last_move_of_each_production_off_a_server,
                books_a_move_that_evens_out_while_the_pool_is_as_seen,
                books_no_move_that_evens_out_once_a_server_changed,
                books_a_move_that_evens_out_beside_what_spreads_set_aside,
                books_no_move_that_evens_out_while_the_team_has_one_under_way,
                books_no_move_that_evens_out_of_an_app_that_rests,
                of_two_control_planes_that_even_out_at_once_one_books,
                finds_the_last_move_of_an_app_over_or_not,
                fails_an_app_over_from_a_quiet_server_once,
                fails_over_only_from_a_server_whose_agent_is_quiet,
                fails_over_onto_a_calling_active_server_of_the_same_team_alone,
                fails_over_onto_room_left_beside_a_servers_apps_and_bookings,
                a_server_that_has_not_said_its_memory_has_room_for_any_app,
                fails_over_no_app_while_a_move_of_it_holds_room,
                fails_over_an_app_whose_move_switched_onto_the_failed_server_and_ends_it,
                fails_over_an_app_whose_move_already_runs_where_it_failed,
                fails_over_an_app_leaving_its_finished_move_as_it_was,
                of_two_apps_failing_over_onto_room_for_one_one_lands);
        }
    };
}
