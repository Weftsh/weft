//! The `MoveStore` contract's cases on room (`RoomOn` in `specs/tla/Moves.tla`, `MovesMC.must-fail-unbooked.cfg`): what
//! is placed, booked and spread on a server is taken, for a new placement and for a move alike.

use weft_domain::{
    AgentReport, EnvTarget, Move, MoveEvent, Placement, ProjectId, Spread, SpreadEvent, SpreadPhase,
};
use weft_ports::{MoveStore, ServerStore, SpreadStore};

use super::{at, booking, called_in, id, placed};
use crate::server_store::{ours, server};

/// srv_1 with `shop` on it and room for anything, and srv_2, whose agent takes figures and said `memory_mb`, with `docs`.
async fn shop_beside_docs(store: &impl ServerStore, memory_mb: Option<u64>) {
    store.seen(&server("srv_1"), &ours(), &AgentReport::new("0.1.0", None), at(1)).await.unwrap();
    let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", memory_mb) };
    assert!(store.seen(&server("srv_2"), &ours(), &report, at(1)).await.unwrap());
    placed(store, "shop", "srv_1").await;
    placed(store, "docs", "srv_2").await;
}

/// Whether the move of a new app that has `memory_mb` on srv_1 onto srv_2, holding that there, is booked.
async fn books(store: &(impl ServerStore + MoveStore), memory_mb: u64) -> bool {
    let app = format!("has{memory_mb}");
    assert!(takes(store, &app, "srv_1", memory_mb).await);
    store.book(Move { memory_mb, ..booking("mov_1", &app, "srv_1", "srv_2", 5) }).await.unwrap()
}

/// Whether a new app of `memory_mb` may be placed on `on`.
async fn takes(store: &impl ServerStore, name: &str, on: &str, memory_mb: u64) -> bool {
    let project = ProjectId::parse(name).unwrap();
    let (environment, server, placed_at) = (EnvTarget::Production, server(on), at(9));
    let new = Placement { project, environment, server, memory_mb, placed_at };
    store.place(new).await.unwrap().is_some()
}

/// An app placed on the target since the move was decided took its room.
pub async fn books_no_move_that_no_longer_fits_its_target(store: &(impl ServerStore + MoveStore)) {
    shop_beside_docs(store, Some(600)).await;
    assert!(
        !store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap(),
        "docs leaves 88 MB of 600"
    );
    assert!(!books(store, 89).await, "a megabyte too many");
    assert!(store.moving().await.unwrap().is_empty(), "nothing is written");
    assert!(books(store, 88).await, "what the move holds fills srv_2 exactly");
}

/// srv_2 with 2048 MB, on which docs, a spread of blog and then the move of shop each hold 512. The spread.
async fn holds_one_of_each(store: &(impl ServerStore + MoveStore + SpreadStore)) -> Spread {
    shop_beside_docs(store, Some(2048)).await;
    called_in(store, "srv_3", &ours()).await;
    placed(store, "blog", "srv_3").await;
    let blog = Spread {
        team: ours(),
        project: ProjectId::parse("blog").unwrap(),
        server: server("srv_2"),
        memory_mb: 512,
        phase: SpreadPhase::Starting,
        made_at: at(3),
        left_at: None,
    };
    assert!(store.spread(blog.clone(), at(0)).await.unwrap());
    assert!(!books(store, 1025).await, "docs and blog's spread leave 1024");
    assert!(store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap());
    blog
}

pub async fn counts_placements_bookings_and_spreads_as_taken_when_it_places_and_books(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    let blog = holds_one_of_each(store).await;
    assert!(!takes(store, "new", "srv_2", 513).await, "the move booked for shop holds 512 more");
    for event in [MoveEvent::Stage, MoveEvent::Switch] {
        assert!(store.advance(&id("mov_1"), event, at(6), None).await.unwrap());
        assert!(!takes(store, "new", "srv_2", 513).await, "{event:?}: held by the move, then placed");
    }
    assert!(takes(store, "new", "srv_2", 512).await, "and counted once");
    assert!(!takes(store, "more", "srv_2", 1).await, "srv_2 is full");
    assert!(store.advance_spread(&blog.project, &blog.server, SpreadEvent::End).await.unwrap());
    assert!(takes(store, "more", "srv_2", 512).await, "blog's spread ended");
}

pub async fn books_onto_a_server_that_has_not_said_its_memory(store: &(impl ServerStore + MoveStore)) {
    shop_beside_docs(store, None).await;
    assert!(books(store, 1 << 40).await, "it takes any app, as placement has it");
}
