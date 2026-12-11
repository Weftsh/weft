//! The `MoveStore` contract's cases for a failed server's apps (decision 0177, `specs/tla/ServerFailover.tla`):
//! `fail_over` places an app on another server only from a quiet server onto a calling one of the same team with
//! room for it, and only once.

use weft_domain::{AgentReport, MoveEvent, Placement, Standing, TeamId};
use weft_ports::{MoveStore, ServerStore};

use super::{at, booking, id, placed, where_is};
use crate::server_store::{ours, server, team};

/// Agents that last called at this time or before are quiet; those that called after it are calling.
const CUTOFF: u64 = 50;

/// The agent of `id` calls at `ms`, saying it has `memory_mb`.
async fn calls(store: &impl ServerStore, id: &str, of: &TeamId, ms: u64, memory_mb: Option<u64>) {
    store.seen(&server(id), of, &AgentReport::new("0.1.0", memory_mb), at(ms)).await.unwrap();
}

/// `project`'s production as the store has it placed now.
async fn app(store: &impl ServerStore, project: &str) -> Placement {
    let all = store.placements().await.unwrap();
    all.into_iter().find(|p| p.project.as_str() == project).unwrap()
}

/// `shop` placed on srv_1, whose agent last called at 10, and srv_2 calling at 100 with `memory_mb`.
async fn failed(store: &(impl ServerStore + MoveStore), memory_mb: Option<u64>) {
    calls(store, "srv_1", &ours(), 10, Some(4096)).await;
    placed(store, "shop", "srv_1").await;
    calls(store, "srv_2", &ours(), 100, memory_mb).await;
}

/// Fails `placement` over to `to` as a control plane would at `ms`, by the cutoff above.
async fn fail_over(store: &impl MoveStore, placement: &Placement, to: &str, ms: u64) -> bool {
    store.fail_over(placement, &server(to), at(CUTOFF), at(ms)).await.unwrap()
}

pub async fn fails_an_app_over_from_a_quiet_server_once(store: &(impl ServerStore + MoveStore)) {
    failed(store, Some(4096)).await;
    let shop = app(store, "shop").await;
    assert!(fail_over(store, &shop, "srv_2", 101).await);
    let now = app(store, "shop").await;
    assert_eq!(
        (now.server, now.placed_at),
        (server("srv_2"), at(101)),
        "placed on srv_2 when it failed over"
    );
    assert!(!fail_over(store, &shop, "srv_2", 102).await, "shop has left srv_1 already");
    assert!(store.moving().await.unwrap().is_empty(), "no move was booked for it");
}

pub async fn fails_over_only_from_a_server_whose_agent_is_quiet(store: &(impl ServerStore + MoveStore)) {
    failed(store, Some(4096)).await;
    calls(store, "srv_1", &ours(), 60, Some(4096)).await;
    let shop = app(store, "shop").await;
    assert!(!fail_over(store, &shop, "srv_2", 101).await, "srv_1's agent called after the cutoff");
    assert_eq!(where_is(store, "shop").await, "srv_1");
    assert!(
        store.fail_over(&shop, &server("srv_2"), at(70), at(101)).await.unwrap(),
        "quiet by a later cutoff"
    );
}

pub async fn fails_over_onto_a_calling_active_server_of_the_same_team_alone(
    store: &(impl ServerStore + MoveStore),
) {
    failed(store, Some(4096)).await;
    calls(store, "srv_3", &ours(), 10, Some(4096)).await;
    calls(store, "srv_4", &team("team_b"), 100, Some(4096)).await;
    calls(store, "srv_5", &ours(), 100, Some(4096)).await;
    assert!(store.stand(&server("srv_5"), Standing::Active, Standing::Draining, false).await.unwrap());
    let shop = app(store, "shop").await;
    for (to, why) in
        [("srv_3", "quiet"), ("srv_4", "another team's"), ("srv_5", "draining"), ("srv_9", "unknown")]
    {
        assert!(!fail_over(store, &shop, to, 101).await, "{to} is {why}");
    }
    assert_eq!(where_is(store, "shop").await, "srv_1");
}

pub async fn fails_over_onto_room_left_beside_a_servers_apps_and_bookings(
    store: &(impl ServerStore + MoveStore),
) {
    failed(store, Some(1024)).await;
    calls(store, "srv_3", &ours(), 100, Some(4096)).await;
    placed(store, "blog", "srv_2").await;
    placed(store, "docs", "srv_3").await;
    assert!(store.book(booking("mov_1", "docs", "srv_3", "srv_2", 90)).await.unwrap());
    let shop = app(store, "shop").await;
    assert!(!fail_over(store, &shop, "srv_2", 101).await, "blog and the move booked for docs fill srv_2");
    let small = Placement { memory_mb: 0, ..shop.clone() };
    assert!(!fail_over(store, &small, "srv_2", 101).await, "the app's room is the store's, not the caller's");
    assert!(store.advance(&id("mov_1"), MoveEvent::Cancel, at(102), Some("cancelled")).await.unwrap());
    assert!(fail_over(store, &shop, "srv_2", 103).await, "512 MB beside blog's 512");
}

pub async fn a_server_that_has_not_said_its_memory_has_room_for_any_app(
    store: &(impl ServerStore + MoveStore),
) {
    failed(store, None).await;
    placed(store, "blog", "srv_2").await;
    let shop = app(store, "shop").await;
    assert!(
        fail_over(store, &shop, "srv_2", 101).await,
        "placement takes such a server to have room for anything"
    );
}

pub async fn fails_over_no_app_while_a_move_of_it_is_under_way(store: &(impl ServerStore + MoveStore)) {
    failed(store, Some(4096)).await;
    calls(store, "srv_3", &ours(), 100, Some(4096)).await;
    assert!(store.book(booking("mov_1", "shop", "srv_1", "srv_3", 90)).await.unwrap());
    let shop = app(store, "shop").await;
    assert!(!fail_over(store, &shop, "srv_2", 101).await, "shop is moving to srv_3");
    assert!(store.advance(&id("mov_1"), MoveEvent::Cancel, at(102), Some("srv_1 failed")).await.unwrap());
    assert!(fail_over(store, &shop, "srv_2", 103).await, "its move was cancelled");
}

pub async fn fails_over_an_app_whose_move_already_runs_where_it_failed(
    store: &(impl ServerStore + MoveStore),
) {
    calls(store, "srv_1", &ours(), 100, Some(4096)).await;
    calls(store, "srv_3", &ours(), 10, Some(4096)).await;
    placed(store, "shop", "srv_1").await;
    calls(store, "srv_2", &ours(), 100, Some(4096)).await;
    assert!(store.book(booking("mov_1", "shop", "srv_1", "srv_3", 5)).await.unwrap());
    for event in [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start] {
        assert!(store.advance(&id("mov_1"), event, at(6), None).await.unwrap(), "{event:?}");
    }
    let shop = app(store, "shop").await;
    assert_eq!(shop.server, server("srv_3"), "the move switched it to srv_3, which then went quiet");
    assert!(
        fail_over(store, &shop, "srv_2", 101).await,
        "a move whose app runs on its target holds it no more"
    );
}

pub async fn of_two_apps_failing_over_onto_room_for_one_one_lands(store: &(impl ServerStore + MoveStore)) {
    failed(store, Some(512)).await;
    placed(store, "blog", "srv_1").await;
    let (shop, blog) = (app(store, "shop").await, app(store, "blog").await);
    assert!(fail_over(store, &shop, "srv_2", 101).await);
    assert!(!fail_over(store, &blog, "srv_2", 101).await, "srv_2's 512 MB hold shop alone");
    assert_eq!(where_is(store, "blog").await, "srv_1", "blog stays, for the autoscaler to find room for");
}
