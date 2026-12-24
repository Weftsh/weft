//! The `MoveStore` contract's cases for the time from which visitors are led to a move's target
//! (`specs/tla/MovedCertificates.tla`): written once, and only between the switch and the move's end.

use weft_domain::{MoveEvent, Timestamp};
use weft_ports::{MoveStore, ServerStore};

use super::{at, booking, id, pool};

/// `shop`'s move `mov_1`, booked and then taken through `events`.
async fn taken_through(store: &(impl ServerStore + MoveStore), events: &[MoveEvent]) {
    pool(store).await;
    assert!(store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap());
    for event in events {
        assert!(store.advance(&id("mov_1"), *event, at(6), None).await.unwrap(), "{event:?}");
    }
}

async fn lead(store: &impl MoveStore, ms: u64) -> bool {
    store.lead(&id("mov_1"), at(ms)).await.unwrap()
}

async fn led_at(store: &impl MoveStore) -> Option<Timestamp> {
    store.find_move(&id("mov_1")).await.unwrap().unwrap().led_at
}

pub async fn leads_a_switched_move_once(store: &(impl ServerStore + MoveStore)) {
    taken_through(store, &[MoveEvent::Stage, MoveEvent::Switch]).await;
    assert_eq!(led_at(store).await, None, "the switch alone leads nobody");
    assert!(lead(store, 7).await);
    assert!(!lead(store, 8).await, "the first time is kept");
    assert_eq!(led_at(store).await, Some(at(7)));
    let listed = store.moving().await.unwrap();
    assert_eq!(listed.iter().map(|m| m.led_at).collect::<Vec<_>>(), [Some(at(7))]);
}

pub async fn leads_a_started_move_and_keeps_when_to_its_end(store: &(impl ServerStore + MoveStore)) {
    taken_through(store, &[MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start]).await;
    assert!(lead(store, 7).await);
    assert!(store.advance(&id("mov_1"), MoveEvent::End, at(8), None).await.unwrap());
    assert!(!lead(store, 9).await);
    assert_eq!(led_at(store).await, Some(at(7)));
}

pub async fn leads_no_move_before_its_switch(store: &(impl ServerStore + MoveStore)) {
    taken_through(store, &[]).await;
    assert!(!lead(store, 7).await, "booked");
    assert!(store.advance(&id("mov_1"), MoveEvent::Stage, at(8), None).await.unwrap());
    assert!(!lead(store, 9).await, "staged");
    assert_eq!(led_at(store).await, None);
    assert!(store.advance(&id("mov_1"), MoveEvent::Cancel, at(10), Some("no")).await.unwrap());
    assert!(!lead(store, 11).await, "cancelled");
    assert_eq!(led_at(store).await, None);
}

pub async fn leads_no_move_that_is_done_or_was_never_booked(store: &(impl ServerStore + MoveStore)) {
    assert!(!lead(store, 4).await, "no such move");
    let to_the_end = [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start, MoveEvent::End];
    taken_through(store, &to_the_end).await;
    assert!(!lead(store, 7).await, "done");
    assert_eq!(led_at(store).await, None);
}
