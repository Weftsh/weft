//! The `MoveStore` contract's cases for the moves that even servers out (decision 0246, `specs/tla/Autoscaler.tla`):
//! `book_even` books one only while the pool is as it was when the move was decided, and `last_move` says when an app
//! moved last.

use weft_domain::autoscale_even::{EvenSeen, ServerSeen};
use weft_domain::{
    AgentReport, EnvTarget, Move, MoveEvent, MovePhase, Placement, ProjectId, ServerLabel, Spread,
    SpreadPhase, Standing, Timestamp,
};
use weft_ports::{MoveStore, ServerStore, SpreadStore};

use super::{at, booking, called_in, id, phase, placed, pool};
use crate::server_store::{ours, server, team};

fn holds(id: &str, memory_reserved_mb: u64) -> ServerSeen {
    ServerSeen { id: server(id), memory_total_mb: Some(4096), memory_reserved_mb, takes_productions: true }
}

/// The pool of `pool`, as whoever decides sees it: `shop` on srv_1 and `blog` on srv_3, no app moved since 1 ms.
fn seen() -> EvenSeen {
    EvenSeen {
        servers: vec![holds("srv_1", 512), holds("srv_2", 0), holds("srv_3", 512)],
        rested_since: at(1),
    }
}

fn shop(name: &str, ms: u64) -> Move {
    booking(name, "shop", "srv_1", "srv_2", ms)
}

pub async fn books_a_move_that_evens_out_while_the_pool_is_as_seen(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    called_in(store, "srv_theirs", &team("team_b")).await;
    assert!(store.book_even(shop("mov_1", 5), &seen()).await.unwrap());
    assert_eq!(phase(store, "mov_1").await, MovePhase::Booked);
}

/// Each server the decision weighed counts, not only the two the app moves between: the room left on the others is why
/// the last room for a production was not taken away.
pub async fn books_no_move_that_evens_out_once_a_server_changed(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    let refused = async |name: &str, seen: &EvenSeen, why: &str| {
        assert!(!store.book_even(shop(name, 5), seen).await.unwrap(), "{why}");
    };
    let mut other = seen();
    other.servers.push(holds("srv_4", 0));
    refused("mov_1", &other, "a server that never called in").await;
    called_in(store, "srv_4", &team("team_b")).await;
    refused("mov_1", &other, "another team's server").await;

    placed(store, "docs", "srv_3").await;
    refused("mov_1", &seen(), "an app came to a server").await;
    let mut now = seen();
    now.servers[2].memory_reserved_mb = 1024;

    let build = ServerLabel::parse_set("build").unwrap();
    assert!(store.label(&ours(), &server("srv_3"), build).await.unwrap());
    refused("mov_1", &now, "a server takes no productions any more").await;
    now.servers[2].takes_productions = false;

    let smaller = AgentReport::new("0.1.0", Some(2048));
    store.seen(&server("srv_3"), &ours(), &smaller, at(4)).await.unwrap();
    refused("mov_1", &now, "a server has less memory").await;
    let untold = AgentReport::new("0.1.0", None);
    store.seen(&server("srv_3"), &ours(), &untold, at(4)).await.unwrap();
    refused("mov_1", &now, "a server cannot tell its memory").await;
    now.servers[2].memory_total_mb = None;

    store.stand(&server("srv_3"), Standing::Active, Standing::Draining, true).await.unwrap();
    refused("mov_1", &now, "a server drains").await;
    store.stand(&server("srv_3"), Standing::Draining, Standing::Active, false).await.unwrap();
    assert!(store.book_even(shop("mov_1", 5), &now).await.unwrap(), "as it is now");
}

/// What a spread sets aside counts, and so does what a booked move holds on its target: both are in what was seen.
pub async fn books_a_move_that_evens_out_beside_what_spreads_set_aside(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    let spread = Spread {
        team: ours(),
        project: ProjectId::parse("blog").unwrap(),
        server: server("srv_1"),
        memory_mb: 512,
        phase: SpreadPhase::Starting,
        made_at: at(3),
        left_at: None,
    };
    assert!(store.spread(spread, at(0)).await.unwrap());
    assert!(!store.book_even(shop("mov_1", 5), &seen()).await.unwrap(), "blog spread to srv_1 since");
    let mut now = seen();
    now.servers[0].memory_reserved_mb = 1024;
    assert!(store.book_even(shop("mov_1", 5), &now).await.unwrap());
}

/// One at a time, between whichever servers of the team: until the app runs on its target.
pub async fn books_no_move_that_evens_out_while_the_team_has_one_under_way(
    store: &(impl ServerStore + MoveStore),
) {
    pool(store).await;
    called_in(store, "srv_4", &ours()).await;
    let blog = booking("mov_1", "blog", "srv_3", "srv_4", 5);
    assert!(store.book(blog).await.unwrap());
    let mut with_it = seen();
    with_it.servers.push(holds("srv_4", 512));
    for (event, ms) in [(MoveEvent::Stage, 6), (MoveEvent::Switch, 7)] {
        assert!(!store.book_even(shop("mov_2", ms), &with_it).await.unwrap(), "before {event:?}");
        assert!(store.advance(&id("mov_1"), event, at(ms), None).await.unwrap());
    }
    with_it.servers[2].memory_reserved_mb = 0;
    assert!(!store.book_even(shop("mov_2", 8), &with_it).await.unwrap(), "blog does not run there yet");
    assert!(store.advance(&id("mov_1"), MoveEvent::Start, at(8), None).await.unwrap());
    assert!(store.book_even(shop("mov_2", 9), &with_it).await.unwrap(), "blog runs on srv_4");
}

/// `AutoscalerMC.must-fail-even-again.cfg`: an app whose move was cancelled rests, as one that moved does.
pub async fn books_no_move_that_evens_out_of_an_app_that_rests(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    assert!(store.book_even(shop("mov_1", 5), &seen()).await.unwrap());
    assert!(store.advance(&id("mov_1"), MoveEvent::Cancel, at(9), Some("no room")).await.unwrap());
    let since = |ms| EvenSeen { rested_since: at(ms), ..seen() };
    assert!(!store.book_even(shop("mov_2", 10), &since(8)).await.unwrap(), "cancelled since");
    let blog = booking("mov_3", "blog", "srv_3", "srv_2", 10);
    assert!(store.book_even(blog, &since(8)).await.unwrap(), "another app has rested");
    assert!(store.advance(&id("mov_3"), MoveEvent::Cancel, at(10), None).await.unwrap());
    assert!(store.book_even(shop("mov_2", 11), &since(9)).await.unwrap(), "rested");
}

/// `AutoscalerMC.must-fail-even-unchecked.cfg`: two control planes decide on the same pool, each for another app, and the
/// emptiest server would become the fullest.
pub async fn of_two_control_planes_that_even_out_at_once_one_books(store: &(impl ServerStore + MoveStore)) {
    pool(store).await;
    called_in(store, "srv_4", &ours()).await;
    let mut all = seen();
    all.servers.push(holds("srv_4", 0));
    assert!(store.book_even(shop("mov_1", 5), &all).await.unwrap());
    let other = booking("mov_2", "blog", "srv_3", "srv_4", 5);
    assert!(!store.book_even(other, &all).await.unwrap(), "decided on what was there before mov_1");
    assert_eq!(store.moving().await.unwrap().len(), 1);
}

/// The newest move of `shop`'s `environment`: its id, its phase and when that changed.
async fn last(store: &impl MoveStore, environment: EnvTarget) -> Option<(String, MovePhase, Timestamp)> {
    let shop = ProjectId::parse("shop").unwrap();
    let found = store.last_move(&shop, environment).await.unwrap();
    found.map(|m| (m.id.to_string(), m.phase, m.changed_at))
}

pub async fn finds_the_last_move_of_an_app_over_or_not(store: &(impl ServerStore + MoveStore)) {
    use EnvTarget::Production;
    pool(store).await;
    assert_eq!(last(store, Production).await, None, "it never moved");
    assert!(store.book(shop("mov_1", 5)).await.unwrap());
    assert!(store.advance(&id("mov_1"), MoveEvent::Cancel, at(6), None).await.unwrap());
    assert_eq!(last(store, Production).await, Some(("mov_1".to_owned(), MovePhase::Cancelled, at(6))));
    assert!(store.book(booking("mov_0", "blog", "srv_3", "srv_2", 7)).await.unwrap());
    assert!(store.advance(&id("mov_0"), MoveEvent::Cancel, at(7), None).await.unwrap());
    assert!(store.book(shop("mov_2", 8)).await.unwrap());
    assert_eq!(last(store, Production).await, Some(("mov_2".to_owned(), MovePhase::Booked, at(8))));
    finds_those_of_many_at_once(store).await;
}

/// After `mov_0` of `blog` and `mov_1` and `mov_2` of `shop`: once its previews moved too, the newest of each app.
async fn finds_those_of_many_at_once(store: &(impl ServerStore + MoveStore)) {
    use EnvTarget::Preview;
    assert_eq!(last(store, Preview).await, None, "its previews are an app of their own");
    let previews = Placement {
        project: ProjectId::parse("shop").unwrap(),
        environment: Preview,
        server: server("srv_1"),
        memory_mb: 256,
        placed_at: at(8),
    };
    store.place(previews).await.unwrap();
    assert!(store.advance(&id("mov_2"), MoveEvent::Cancel, at(9), None).await.unwrap());
    let previews =
        Move { environment: Preview, memory_mb: 256, ..booking("mov_3", "shop", "srv_1", "srv_2", 10) };
    assert!(store.book(previews).await.unwrap());
    let asked = ["shop", "never", "blog"].map(|p| ProjectId::parse(p).unwrap());
    let ids = |moves: Vec<Move>| moves.into_iter().map(|m| m.id.to_string()).collect::<Vec<_>>();
    assert_eq!(ids(store.last_moves(&asked).await.unwrap()), ["mov_0", "mov_2", "mov_3"], "of each app one");
    assert_eq!(ids(store.last_moves(&asked[2..]).await.unwrap()), ["mov_0"], "of those asked about alone");
    assert_eq!(store.last_moves(&[]).await.unwrap(), Vec::new());
}
