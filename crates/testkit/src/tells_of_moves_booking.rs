//! The `TellsOfMoves` contract's cases of a move that is booked (`specs/tla/StepTold.tla`; what may be booked is `Moves`'s,
//! `WhoDrains`'s and `Autoscaler`'s). Each looks at the log right after the booking, with no call in between: nothing may
//! be left to its caller.

use weft_domain::autoscale_even::{EvenSeen, ServerSeen};
use weft_domain::{
    AgentReport, EnvTarget, Move, MoveCause, MoveEvent, MoveId, Placement, ProjectId, Standing,
};
use weft_ports::{ActivityStore, AlertStore, OnlyWhile, ServerStore, TellsOfMoves};

use super::{at, confirmed, said, to_move_for, unwritable, word};
use crate::all_at_once;
use crate::server_store::{ours, server};

/// The pool of `to_move_for`, with `reserved_mb` set aside on srv_1.
fn seen(reserved_mb: u64) -> EvenSeen {
    let holds = |id: &str, memory_reserved_mb| ServerSeen {
        id: server(id),
        memory_total_mb: Some(4096),
        memory_reserved_mb,
        takes_productions: true,
    };
    EvenSeen { servers: vec![holds("srv_1", reserved_mb), holds("srv_2", 0)], rested_since: at(9) }
}

fn named(id: &str, booking: &Move) -> Move {
    Move { id: MoveId::parse(id).unwrap(), ..booking.clone() }
}

async fn calls_in(store: &impl ServerStore, id: &str, memory_mb: u64) {
    let report = AgentReport::new("0.1.0", Some(memory_mb));
    assert!(store.seen(&server(id), &ours(), &report, at(3)).await.unwrap());
}

async fn drains(store: &impl ServerStore) {
    let (is, to) = (Standing::Active, Standing::Draining);
    assert!(store.stand(&server("srv_1"), is, to, false).await.unwrap());
}

/// `StepToldMC.must-fail-split.cfg`, by each of the rules a move is booked by.
pub async fn a_booking_has_its_entry_right_after_it<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let shop = to_move_for(store, MoveCause::Drain).await;
    let seen = seen(512);
    let rules = [
        ("mov_1", OnlyWhile::Allowed, "off a busy server"),
        ("mov_2", OnlyWhile::Seen(&seen), "to even two out"),
        ("mov_3", OnlyWhile::Drained, "off a drained one"),
    ];
    let mut told = Vec::new();
    for (id, only, what) in rules {
        if matches!(only, OnlyWhile::Drained) {
            drains(store).await;
        }
        let booking = named(id, &shop);
        assert!(store.book_telling(log, booking.clone(), only, &word(5, what)).await.unwrap(), "{what}");
        told.push(what);
        assert_eq!(said(log).await, told);
        let booked = store.moving().await.unwrap();
        assert_eq!(booked, std::slice::from_ref(&booking), "all that `book` does");
        assert!(store.advance(&booking.id, MoveEvent::Cancel, at(6), None).await.unwrap());
    }
}

/// `StepToldMC.must-fail-blind.cfg`, by the rules of `MoveStore::book`, `book_drain` and `book_even`.
pub async fn a_booking_that_is_refused_writes_nothing<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let shop = to_move_for(store, MoveCause::Drain).await;
    calls_in(store, "srv_3", 256).await;
    calls_in(store, "srv_4", 4096).await;
    let refused = async |booking: Move, only: OnlyWhile<'_>, why: &str| {
        let as_it_was = store.moving().await.unwrap();
        assert!(!store.book_telling(log, booking, only, &word(5, why)).await.unwrap(), "{why}");
        assert!(said(log).await.is_empty(), "{why}");
        assert_eq!(store.moving().await.unwrap(), as_it_was, "{why}");
    };
    let to = |id: &str| Move { to: server(id), ..named("mov_2", &shop) };
    refused(to("srv_3"), OnlyWhile::Allowed, "no room on srv_3").await;
    refused(to("srv_2"), OnlyWhile::Seen(&seen(0)), "srv_1 holds more than was seen").await;
    refused(to("srv_2"), OnlyWhile::Drained, "srv_1 does not drain").await;
    assert!(store.book(shop.clone()).await.unwrap());
    refused(to("srv_4"), OnlyWhile::Allowed, "shop moves already").await;
    assert!(store.advance(&shop.id, MoveEvent::Cancel, at(6), None).await.unwrap());
    refused(shop.clone(), OnlyWhile::Allowed, "mov_1 was booked before").await;
}

pub async fn of_two_bookings_of_one_app_at_once_one_alone_is_made_and_told<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let shop = to_move_for(store, MoveCause::Drain).await;
    calls_in(store, "srv_3", 4096).await;
    let bookings = [("mov_1", "srv_2"), ("mov_2", "srv_3")];
    let calls = bookings.map(async |(id, to)| {
        let booking = Move { to: server(to), ..named(id, &shop) };
        store.book_telling(log, booking, OnlyWhile::Allowed, &word(5, id)).await
    });
    let took: Vec<bool> = all_at_once(calls.into()).await.into_iter().map(Result::unwrap).collect();
    assert_eq!(took.iter().filter(|took| **took).count(), 1, "{took:?}");
    let one = if took[0] { "mov_1" } else { "mov_2" };
    assert_eq!(said(log).await, [one]);
    let booked = store.moving().await.unwrap();
    assert_eq!(booked.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), [one], "the one that is told");
}

/// So that the next look finds the app still to be moved, and tells of it; srv_2 has room for one app.
pub async fn leaves_no_move_and_holds_no_room_when_a_bookings_word_cannot_be_written<S, A>(
    (store, log): &(S, A),
) where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let shop = to_move_for(store, MoveCause::Drain).await;
    calls_in(store, "srv_2", 512).await;
    calls_in(store, "srv_3", 4096).await;
    let docs = Placement {
        project: ProjectId::parse("docs").unwrap(),
        environment: EnvTarget::Production,
        server: server("srv_3"),
        memory_mb: 512,
        placed_at: at(4),
    };
    store.place(docs.clone()).await.unwrap().unwrap();
    confirmed(log).await;
    let lost = unwritable(5, "lost");
    store.book_telling(log, shop.clone(), OnlyWhile::Allowed, &lost).await.unwrap_err();
    assert_eq!(store.find_move(&shop.id).await.unwrap(), None);
    assert!(said(log).await.is_empty(), "no half of the word is kept");
    let docs = Move { project: docs.project, from: docs.server, ..named("mov_2", &shop) };
    assert!(
        store.book_telling(log, docs, OnlyWhile::Allowed, &word(6, "told")).await.unwrap(),
        "it has room"
    );
    assert_eq!(said(log).await, ["told"]);
}
