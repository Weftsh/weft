//! The `SpreadStore` contract's cases where spreads meet the rest of the store: a drain ends a server's spreads, no
//! server running one is retired, no move books an app onto a server it spreads to, and a failover counts spreads
//! in its target's room and makes a serving spread of the app its home.

use weft_domain::{Placement, SpreadEvent, SpreadPhase, Standing};
use weft_ports::{MoveStore, ServerStore, SpreadStore};

use super::{CUTOFF, at, calls, leaving, phase, placed, pool, project, spread, step};
use crate::server_store::{ours, server};

const WHY: &str = "srv_1 failed: its agent has been quiet for 30 s";

/// `shop`'s production as the store has it placed now.
async fn shop(store: &impl ServerStore) -> Placement {
    let all = store.placements().await.unwrap();
    all.into_iter().find(|p| p.project.as_str() == "shop").unwrap()
}

/// `shop` placed on srv_1, whose agent last called at 10, and srv_2 calling at 100 with `memory_mb`.
async fn home_failed(store: &impl ServerStore, memory_mb: Option<u64>) {
    calls(store, "srv_1", &ours(), 10, Some(4096)).await;
    placed(store, "shop", "srv_1").await;
    calls(store, "srv_2", &ours(), 100, memory_mb).await;
}

/// Spreads `shop` to srv_2 as srv_2's agent still calls at 100, then takes it through `events`, and lets srv_1 go
/// quiet: it last called at 10, before the cutoff.
async fn spread_then_home_failed(
    store: &(impl ServerStore + SpreadStore),
    events: &[SpreadEvent],
) -> Placement {
    calls(store, "srv_1", &ours(), 100, Some(4096)).await;
    placed(store, "shop", "srv_1").await;
    calls(store, "srv_2", &ours(), 100, Some(1024)).await;
    assert!(spread(store, "shop", "srv_2", 5).await);
    for event in events {
        assert!(step(store, "shop", "srv_2", *event).await, "{event:?}");
    }
    calls(store, "srv_1", &ours(), 10, Some(4096)).await;
    shop(store).await
}

async fn fail_over(store: &impl MoveStore, app: &Placement, to: &str) -> bool {
    store.fail_over(app, &server(to), at(CUTOFF), at(101), WHY).await.unwrap()
}

async fn drain(store: &impl ServerStore, from: Standing, to: Standing) -> bool {
    store.stand(&server("srv_2"), from, to, false).await.unwrap()
}

pub async fn a_drain_ends_a_starting_spread_and_makes_a_serving_one_leave(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    assert!(spread(store, "shop", "srv_2", 5).await);
    assert!(spread(store, "blog", "srv_2", 6).await);
    assert!(step(store, "blog", "srv_2", SpreadEvent::Serve).await);
    assert!(spread(store, "shop", "srv_3", 7).await);
    assert!(!drain(store, Standing::Draining, Standing::Active).await);
    assert_eq!(phase(store, "shop", "srv_2").await, SpreadPhase::Starting, "a refused stand changes nothing");
    assert!(drain(store, Standing::Active, Standing::Draining).await);
    let phases = (
        phase(store, "shop", "srv_2").await,
        phase(store, "blog", "srv_2").await,
        phase(store, "shop", "srv_3").await,
    );
    assert_eq!(
        phases,
        (SpreadPhase::None, SpreadPhase::Leaving, SpreadPhase::Starting),
        "a starting spread ends at once, a serving one leaves, and srv_3's are its own"
    );
}

pub async fn a_drain_leaves_a_leaving_spread_as_it_was_and_an_undrain_brings_none_back(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    leaving(store, "shop", 5).await;
    assert!(spread(store, "blog", "srv_2", 6).await);
    assert!(step(store, "blog", "srv_2", SpreadEvent::Serve).await);
    assert!(store.names_left(&project("shop"), &server("srv_2"), at(8)).await.unwrap());
    assert!(drain(store, Standing::Active, Standing::Draining).await);
    let all = store.spreads().await.unwrap();
    let left = |name: &str| all.iter().find(|s| s.project.as_str() == name).and_then(|s| s.left_at);
    assert_eq!((left("shop"), left("blog")), (Some(at(8)), None), "the names have not left blog yet");
    assert!(drain(store, Standing::Draining, Standing::Active).await);
    let phases = (phase(store, "shop", "srv_2").await, phase(store, "blog", "srv_2").await);
    assert_eq!(phases, (SpreadPhase::Leaving, SpreadPhase::Leaving), "an undrain brings no spread back");
}

pub async fn retires_no_server_a_spread_runs_on(store: &(impl ServerStore + MoveStore + SpreadStore)) {
    pool(store).await;
    assert!(spread(store, "shop", "srv_2", 5).await);
    assert!(step(store, "shop", "srv_2", SpreadEvent::Serve).await);
    assert!(store.stand(&server("srv_2"), Standing::Active, Standing::Draining, false).await.unwrap());
    assert!(!store.retire(&server("srv_2")).await.unwrap(), "shop's spread still serves what reaches it");
    assert!(store.names_left(&project("shop"), &server("srv_2"), at(6)).await.unwrap());
    assert!(step(store, "shop", "srv_2", SpreadEvent::Gone).await);
    assert!(store.retire(&server("srv_2")).await.unwrap(), "nothing runs there any more");
}

async fn standing(store: &impl ServerStore, id: &str) -> Standing {
    let all = store.list(&ours()).await.unwrap();
    all.iter().find(|s| s.id == server(id)).unwrap().standing
}

/// Asks for `id` drained and retired in one step where something keeps it: it and every spread are as they were.
async fn kept(store: &(impl ServerStore + SpreadStore), id: &str, why: &str) {
    let before = (standing(store, id).await, store.spreads().await.unwrap());
    assert!(!store.drain_and_retire(&server(id)).await.unwrap(), "{id}: {why}");
    assert_eq!((standing(store, id).await, store.spreads().await.unwrap()), before, "{id}: {why}");
}

pub async fn a_removal_refused_leaves_the_server_and_its_spreads_as_they_stood(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    kept(store, "srv_1", "shop is placed there").await;
    assert!(spread(store, "shop", "srv_2", 5).await);
    assert!(step(store, "shop", "srv_2", SpreadEvent::Serve).await);
    assert!(spread(store, "blog", "srv_2", 6).await);
    kept(store, "srv_2", "shop is served there, and blog starts").await;
    assert!(drain(store, Standing::Active, Standing::Draining).await);
    kept(store, "srv_2", "shop still leaves it").await;
    calls(store, "srv_4", &ours(), 100, Some(4096)).await;
    let onto_srv_4 = crate::move_store::booking("mov_1", "shop", "srv_1", "srv_4", 9);
    assert!(store.book(onto_srv_4).await.unwrap());
    kept(store, "srv_4", "shop is on its way there").await;
}

pub async fn a_removal_drains_and_retires_a_server_nothing_is_served_from(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    assert!(spread(store, "shop", "srv_2", 5).await);
    assert!(store.drain_and_retire(&server("srv_2")).await.unwrap(), "shop only starts there");
    assert!(store.spreads().await.unwrap().is_empty(), "its spread ended with the server");
    calls(store, "srv_4", &ours(), 100, Some(4096)).await;
    assert!(store.stand(&server("srv_4"), Standing::Active, Standing::Draining, false).await.unwrap());
    assert!(store.drain_and_retire(&server("srv_4")).await.unwrap(), "one that drains already");
    let stand = (standing(store, "srv_2").await, standing(store, "srv_4").await);
    assert_eq!(stand, (Standing::Retired, Standing::Retired));
    kept(store, "srv_4", "retired already").await;
}

pub async fn books_no_move_of_an_app_onto_a_server_it_spreads_to(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    calls(store, "srv_4", &ours(), 100, Some(4096)).await;
    assert!(spread(store, "shop", "srv_2", 5).await);
    let onto_its_spread = crate::move_store::booking("mov_1", "shop", "srv_1", "srv_2", 6);
    assert!(!store.book(onto_its_spread).await.unwrap(), "shop runs on srv_2 already");
    let elsewhere = crate::move_store::booking("mov_1", "shop", "srv_1", "srv_4", 6);
    assert!(store.book(elsewhere).await.unwrap(), "its home may move to another server");
}

pub async fn fails_over_onto_a_serving_spread_making_it_the_home(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    let app = spread_then_home_failed(store, &[SpreadEvent::Serve]).await;
    placed(store, "blog", "srv_2").await;
    assert!(fail_over(store, &app, "srv_2").await, "blog and shop's 512 MB each fill srv_2's 1024 exactly");
    let home = shop(store).await;
    assert_eq!((home.server.as_str(), home.placed_at), ("srv_2", at(101)));
    assert_eq!(phase(store, "shop", "srv_2").await, SpreadPhase::None, "the spread is the home now");
}

pub async fn fails_over_no_app_onto_its_spread_that_starts_or_leaves(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    let app = spread_then_home_failed(store, &[]).await;
    assert!(!fail_over(store, &app, "srv_2").await, "its spread there runs no revision that serves yet");
    assert!(step(store, "shop", "srv_2", SpreadEvent::Serve).await);
    assert!(step(store, "shop", "srv_2", SpreadEvent::End).await);
    assert!(!fail_over(store, &app, "srv_2").await, "its names are leaving srv_2");
    assert_eq!(shop(store).await.server.as_str(), "srv_1", "a refused failover moves nothing");
    assert_eq!(phase(store, "shop", "srv_2").await, SpreadPhase::Leaving, "nor ends the spread");
    calls(store, "srv_3", &ours(), 100, Some(4096)).await;
    assert!(fail_over(store, &app, "srv_3").await, "another server");
}

pub async fn fails_over_onto_room_counting_what_is_spread_there(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    home_failed(store, Some(1024)).await;
    calls(store, "srv_3", &ours(), 100, Some(4096)).await;
    placed(store, "blog", "srv_3").await;
    placed(store, "docs", "srv_2").await;
    assert!(spread(store, "blog", "srv_2", 5).await);
    let app = shop(store).await;
    assert!(!fail_over(store, &app, "srv_2").await, "docs and blog's spread fill srv_2");
    assert!(step(store, "blog", "srv_2", SpreadEvent::End).await);
    assert!(fail_over(store, &app, "srv_2").await, "blog's spread ended");
}

pub async fn of_two_spreads_onto_room_for_one_one_lands(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    calls(store, "srv_4", &ours(), 100, Some(512)).await;
    assert!(spread(store, "shop", "srv_4", 5).await);
    assert!(!spread(store, "blog", "srv_4", 5).await, "srv_4's 512 MB hold shop's spread alone");
    let landed: Vec<String> = store.spreads().await.unwrap().iter().map(|s| s.project.to_string()).collect();
    assert_eq!(landed, ["shop"]);
}
