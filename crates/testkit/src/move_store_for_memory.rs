//! The `MoveStore` contract's cases on a move for memory (decision 0257): an app whose deploy needs more than its server
//! has left goes to one that has it. `BookForMemory`, `Cancel` and `Switch` in `specs/tla/AppMemory.tla`.

use weft_domain::{EnvTarget, Move, MoveCause, MoveEvent, ProjectId};
use weft_ports::{MoveStore, ServerStore};

use super::figures::{calls, fails_over, hands, has, on, placed, shop_has, shop_with};
use super::{at, booking, id};

const SWITCHES: [MoveEvent; 2] = [MoveEvent::Stage, MoveEvent::Switch];

/// shop's move for memory from srv_1 to `to`, booked at `ms` with `memory_mb`: whether it is.
async fn books(store: &impl MoveStore, name: &str, to: &str, ms: u64, memory_mb: u64) -> bool {
    let cause = MoveCause::Memory;
    store.book(Move { memory_mb, cause, ..booking(name, "shop", "srv_1", to, ms) }).await.unwrap()
}

/// The move called `name` takes each of `events` at `ms`.
async fn takes(store: &impl MoveStore, name: &str, events: &[MoveEvent], ms: u64) {
    for event in events {
        assert!(store.advance(&id(name), *event, at(ms), None).await.unwrap(), "{name}: {event:?}");
    }
}

async fn cancels(store: &impl MoveStore, name: &str, ms: u64) {
    assert!(store.advance(&id(name), MoveEvent::Cancel, at(ms), Some("no build")).await.unwrap(), "{name}");
}

/// `BookForMemory`: the app failed over since the move was decided.
pub async fn books_no_move_for_memory_of_an_app_that_left_since(store: &(impl ServerStore + MoveStore)) {
    let shop = shop_with(store, 512).await;
    for name in ["srv_2", "srv_3"] {
        calls(store, name, 100, 4096, true).await;
    }
    assert!(fails_over(store, &shop, 512).await);
    assert!(!books(store, "mov_1", "srv_3", 5, 2048).await);
    assert!(store.moving().await.unwrap().is_empty(), "nothing is written");
    assert_eq!(shop_has(store).await, on("srv_2", 512));
}

/// `BookForMemory`, which books only while the app is `Short`: a deploy handed out in between found the room at home.
pub async fn books_a_move_for_memory_only_with_more_than_is_set_aside_by_then(
    store: &(impl ServerStore + MoveStore),
) {
    shop_with(store, 512).await;
    calls(store, "srv_2", 100, 4096, true).await;
    assert_eq!(hands(store, "shop", "srv_1", "2048").await, 2048);
    for memory_mb in [512, 2047, 2048] {
        assert!(!books(store, "mov_1", "srv_2", 5, memory_mb).await, "{memory_mb}: it has 2048 now");
    }
    assert!(store.moving().await.unwrap().is_empty(), "nothing is written");
    assert!(books(store, "mov_1", "srv_2", 5, 2049).await);
    let moving = store.moving().await.unwrap().remove(0);
    assert_eq!((moving.cause, moving.memory_mb), (MoveCause::Memory, 2049));
}

/// `Target` of `BookForMemory`: another app took some of the room since.
pub async fn books_no_move_for_memory_once_the_targets_room_is_gone(store: &(impl ServerStore + MoveStore)) {
    shop_with(store, 512).await;
    calls(store, "srv_2", 100, 2048, true).await;
    let docs = Move { memory_mb: 1, ..booking("mov_0", "docs", "srv_1", "srv_2", 3) };
    placed(store, "docs", 1).await;
    assert!(store.book(docs).await.unwrap());
    takes(store, "mov_0", &SWITCHES, 4).await;
    takes(store, "mov_0", &[MoveEvent::Start], 4).await;
    assert!(!books(store, "mov_1", "srv_2", 5, 2048).await, "a megabyte too many");
    assert!(store.find_move(&id("mov_1")).await.unwrap().is_none(), "nothing is written");
    assert!(books(store, "mov_1", "srv_2", 5, 2047).await, "it fills srv_2 exactly");
}

/// `BookForMemory` books what the app gets there: such an agent would hold it to 512, whatever is set aside.
pub async fn books_no_move_for_memory_onto_an_agent_that_takes_no_figures(
    store: &(impl ServerStore + MoveStore),
) {
    shop_with(store, 128).await;
    calls(store, "srv_2", 100, 4096, false).await;
    for memory_mb in [512, 2048] {
        assert!(!books(store, "mov_1", "srv_2", 5, memory_mb).await, "{memory_mb}");
    }
    assert!(store.moving().await.unwrap().is_empty(), "nothing is written");
    calls(store, "srv_2", 101, 4096, true).await;
    assert!(books(store, "mov_1", "srv_2", 5, 2048).await, "its agent is updated");
}

/// `Switch` and `Cancel` after `BookForMemory`. srv_1 has 4096 MB.
pub async fn a_switch_for_memory_sets_aside_what_was_booked_and_a_cancel_nothing(
    store: &(impl ServerStore + MoveStore),
) {
    shop_with(store, 512).await;
    calls(store, "srv_2", 100, 2048, true).await;
    assert_eq!(hands(store, "shop", "srv_1", "1024").await, 1024);
    let before = has(store, "shop").await;
    assert!(books(store, "mov_1", "srv_2", 5, 2048).await);
    cancels(store, "mov_1", 6).await;
    assert_eq!(has(store, "shop").await, before, "as before, and so is who has the say");
    assert!(books(store, "mov_2", "srv_2", 7, 2048).await, "srv_2 has all its room again");
    assert_eq!(shop_has(store).await, on("srv_1", 1024), "booked, and it runs there as before");
    takes(store, "mov_2", &SWITCHES, 8).await;
    assert_eq!(shop_has(store).await, on("srv_2", 2048));
    assert_eq!(placed(store, "docs", 4096).await.memory_mb, 4096, "nothing is left of it on srv_1");
}

/// `AppMemoryMC.must-fail-returned.cfg`: the deploy before keeps the say, and must not give back the room found.
pub async fn a_repeated_report_gives_nothing_back_after_a_switch_for_memory(
    store: &(impl ServerStore + MoveStore),
) {
    let shop = shop_with(store, 128).await;
    calls(store, "srv_2", 100, 4096, true).await;
    assert_eq!(hands(store, "shop", "srv_1", "512").await, 512);
    let rev_5 = has(store, "shop").await.1.unwrap().deploy;
    assert!(books(store, "mov_1", "srv_2", 5, 2048).await);
    takes(store, "mov_1", &SWITCHES, 6).await;
    assert!(store.figures_owed().await.unwrap().is_empty(), "no later look gives it back");
    assert!(!store.settle_memory(&shop.project, shop.environment, &rev_5).await.unwrap());
    assert_eq!(shop_has(store).await, on("srv_2", 2048));
}

/// shop's moves for memory cancelled at `ms` or after, each with why.
async fn cancelled(store: &impl MoveStore, environment: EnvTarget, ms: u64) -> Vec<(String, String)> {
    let shop = ProjectId::parse("shop").unwrap();
    let found = store.cancelled_for_memory(&shop, environment, at(ms)).await.unwrap();
    found.into_iter().map(|m| (m.id.to_string(), m.why.unwrap())).collect()
}

/// `Cancel`: a server that cancelled is passed by for the deploy that waited then, whenever its move was booked.
pub async fn lists_an_apps_moves_for_memory_by_when_they_were_cancelled(
    store: &(impl ServerStore + MoveStore),
) {
    shop_with(store, 512).await;
    calls(store, "srv_2", 100, 4096, true).await;
    for (name, booked, ended) in [("mov_3", 5, 19), ("mov_2", 19, 20), ("mov_1", 21, 22)] {
        assert!(books(store, name, "srv_2", booked, 2048).await, "{name}");
        cancels(store, name, ended).await;
    }
    let [last, before] = ["mov_1", "mov_2"].map(|name| (name.to_owned(), "no build".to_owned()));
    let production = EnvTarget::Production;
    assert_eq!(cancelled(store, production, 20).await, [last.clone(), before], "the last cancelled first");
    assert_eq!(cancelled(store, production, 21).await, [last]);
    assert!(cancelled(store, production, 23).await.is_empty());
}

pub async fn lists_no_other_move_as_cancelled_for_memory(store: &(impl ServerStore + MoveStore)) {
    shop_with(store, 512).await;
    placed(store, "docs", 512).await;
    calls(store, "srv_2", 100, 4096, true).await;
    let docs = booking("mov_1", "docs", "srv_1", "srv_2", 5);
    let drained = booking("mov_2", "shop", "srv_1", "srv_2", 5);
    for other in [Move { memory_mb: 2048, cause: MoveCause::Memory, ..docs }, drained] {
        let name = other.id.to_string();
        assert!(store.book(other).await.unwrap(), "{name}");
        cancels(store, &name, 6).await;
    }
    assert!(books(store, "mov_3", "srv_2", 7, 2048).await);
    assert!(cancelled(store, EnvTarget::Production, 0).await.is_empty(), "mov_3 is booked");
    takes(store, "mov_3", &SWITCHES, 8).await;
    takes(store, "mov_3", &[MoveEvent::Start, MoveEvent::End], 9).await;
    assert!(cancelled(store, EnvTarget::Production, 0).await.is_empty(), "mov_3 is done");
    assert!(cancelled(store, EnvTarget::Preview, 0).await.is_empty());
}
