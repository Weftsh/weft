//! The `MoveStore` contract's cases on who drains a server (decision 1459): `Drain`, `Stand`, `Book` and `Stop` in
//! `specs/tla/WhoDrains.tla`.

use weft_domain::{Move, MoveCause, MoveEvent, Standing};
use weft_ports::{MoveStore, ServerStore};

use super::figures::{calls, placed, shop_with};
use super::{at, booking, id};
use crate::server_store::server;

const PERSON: bool = false;
const AUTOSCALER: bool = true;

/// Whether srv_1 now drains, begun or taken over by the autoscaler or a person.
async fn drains(store: &impl ServerStore, from: Standing, autoscaler: bool) -> bool {
    store.stand(&server("srv_1"), from, Standing::Draining, autoscaler).await.unwrap()
}

/// Whether srv_1 takes apps again.
async fn stops(store: &impl ServerStore, autoscaler: bool) -> bool {
    store.stand(&server("srv_1"), Standing::Draining, Standing::Active, autoscaler).await.unwrap()
}

async fn by(store: &impl MoveStore) -> Option<MoveCause> {
    store.drained_by(&server("srv_1")).await.unwrap()
}

pub async fn records_who_drains_a_server_until_it_takes_apps_again(store: &(impl ServerStore + MoveStore)) {
    shop_with(store, 512).await;
    calls(store, "srv_2", 100, 4096, true).await;
    assert_eq!(by(store).await, None, "it does not drain");
    assert_eq!(store.drained_by(&server("srv_unknown")).await.unwrap(), None);
    for (autoscaler, cause) in [(AUTOSCALER, MoveCause::Autoscaler), (PERSON, MoveCause::Drain)] {
        assert!(drains(store, Standing::Active, autoscaler).await, "{cause:?}");
        assert_eq!(by(store).await, Some(cause));
        assert_eq!(store.drained_by(&server("srv_2")).await.unwrap(), None, "another server");
        assert!(stops(store, PERSON).await, "{cause:?}");
        assert_eq!(by(store).await, None, "no longer {cause:?}");
    }
}

/// `WhoDrainsMC.must-fail-unsaid.cfg`.
pub async fn a_person_takes_the_autoscalers_drain_over(store: &(impl ServerStore + MoveStore)) {
    shop_with(store, 512).await;
    calls(store, "srv_2", 100, 4096, true).await;
    assert!(drains(store, Standing::Active, AUTOSCALER).await);
    assert!(!drains(store, Standing::Active, PERSON).await, "it drains already");
    assert_eq!(by(store).await, Some(MoveCause::Autoscaler), "refused, it writes nothing");
    assert!(drains(store, Standing::Draining, PERSON).await);
    assert_eq!(by(store).await, Some(MoveCause::Drain));
}

/// `WhoDrainsMC.must-fail-stops-any.cfg` and `WhoDrainsMC.must-fail-cancels-any.cfg`.
pub async fn the_autoscaler_ends_its_own_drain_and_no_persons(store: &(impl ServerStore + MoveStore)) {
    shop_with(store, 512).await;
    calls(store, "srv_2", 100, 4096, true).await;
    assert!(drains(store, Standing::Active, AUTOSCALER).await);
    assert!(stops(store, AUTOSCALER).await);
    assert!(drains(store, Standing::Active, AUTOSCALER).await);
    assert!(drains(store, Standing::Draining, PERSON).await);
    assert!(!stops(store, AUTOSCALER).await);
    assert_eq!(by(store).await, Some(MoveCause::Drain), "it drains on");
}

/// `WhoDrainsMC.must-fail-looks-first.cfg`: refused in the same step, whatever the autoscaler read before.
pub async fn the_autoscaler_drains_no_server_an_app_leaves_for_memory(
    store: &(impl ServerStore + MoveStore),
) {
    shop_with(store, 512).await;
    placed(store, "docs", 512).await;
    calls(store, "srv_2", 100, 4096, true).await;
    let memory = |name: &str, ms| Move {
        memory_mb: 2048,
        cause: MoveCause::Memory,
        ..booking(name, "shop", "srv_1", "srv_2", ms)
    };
    assert!(store.book(memory("mov_1", 5)).await.unwrap());
    let cancelled = store.advance(&id("mov_1"), MoveEvent::Cancel, at(6), Some("no build")).await;
    assert!(cancelled.unwrap());
    assert!(store.book(memory("mov_2", 7)).await.unwrap());
    for event in [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start] {
        assert!(!drains(store, Standing::Active, AUTOSCALER).await, "before {event:?}");
        assert_eq!(by(store).await, None, "before {event:?}");
        assert!(store.advance(&id("mov_2"), event, at(8), None).await.unwrap());
    }
    assert!(drains(store, Standing::Active, AUTOSCALER).await, "shop runs on srv_2");
}

pub async fn a_person_drains_a_server_an_app_leaves_for_memory(store: &(impl ServerStore + MoveStore)) {
    shop_with(store, 512).await;
    calls(store, "srv_2", 100, 4096, true).await;
    let shop = booking("mov_1", "shop", "srv_1", "srv_2", 5);
    assert!(store.book(Move { memory_mb: 2048, cause: MoveCause::Memory, ..shop }).await.unwrap());
    assert!(drains(store, Standing::Active, PERSON).await);
    assert_eq!(by(store).await, Some(MoveCause::Drain));
}

/// `WhoDrainsMC.must-fail-books-on-trust.cfg`: judged in the same step, whatever the turn read before.
pub async fn books_a_move_of_a_drain_only_while_the_server_drains_for_its_cause(
    store: &(impl ServerStore + MoveStore),
) {
    shop_with(store, 512).await;
    calls(store, "srv_2", 100, 4096, true).await;
    let a_persons = booking("mov_1", "shop", "srv_1", "srv_2", 5);
    let autoscalers = Move { id: id("mov_2"), cause: MoveCause::Autoscaler, ..a_persons.clone() };
    let refused = async |booking: &Move, why: &str| {
        assert!(!store.book_drain(booking.clone()).await.unwrap(), "{why}");
        assert_eq!(store.find_move(&booking.id).await.unwrap(), None, "{why}");
    };
    refused(&a_persons, "it takes apps").await;
    refused(&autoscalers, "it takes apps").await;
    assert!(drains(store, Standing::Active, AUTOSCALER).await);
    refused(&a_persons, "it drains for the autoscaler").await;
    assert!(drains(store, Standing::Draining, PERSON).await);
    refused(&autoscalers, "a person took the drain over").await;
    assert!(stops(store, PERSON).await);
    refused(&a_persons, "it takes apps again").await;
    assert!(drains(store, Standing::Active, AUTOSCALER).await);
    assert!(store.book_drain(autoscalers.clone()).await.unwrap(), "its own drain");
    assert_eq!(store.find_move(&autoscalers.id).await.unwrap(), Some(autoscalers));
}
