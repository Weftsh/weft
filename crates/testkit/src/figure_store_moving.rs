//! The `FigureStore` contract's cases on an app that moves for memory (decision 0257): `Hand` in
//! `specs/tla/AppMemory.tla` while such a move holds room, and once it holds none.

use weft_domain::{Handed, Move, MoveCause, MoveEvent, MoveId, NotHanded, SpreadPhase, SpreadStep, Wants};
use weft_ports::{MoveStore, ServerStore, SpreadStore};

use super::{at, by, calls, drain, handed, hands, has, owed, placed, settles, shop_beside, wants};
use crate::server_store::server;
use crate::spread_store;

/// A move for memory of shop's production from srv_1, where it has 512, to `to`, which holds 2048 for it.
fn for_memory(to: &str) -> Move {
    Move { to: server(to), memory_mb: 2048, cause: MoveCause::Memory, ..drain() }
}

/// shop with 512 on srv_1, which has 688 left beside it, and its move to srv_2, which has 2048 in all.
async fn leaves_for_memory(store: &(impl ServerStore + MoveStore)) {
    shop_beside(store, 688).await;
    calls(store, "srv_2", Some(2048), true).await;
    assert!(store.book(for_memory("srv_2")).await.unwrap());
}

async fn takes(store: &impl MoveStore, event: MoveEvent) {
    assert!(store.advance(&drain().id, event, at(6), Some("stopped")).await.unwrap(), "{event:?}");
}

/// What srv_2 is handed deploy `n` of shop with.
async fn hands_the_target(store: &impl ServerStore, n: u64, figure: &str) -> Result<u64, NotHanded> {
    handed(store, &Wants { server: server("srv_2"), ..wants("shop", n, figure) }).await
}

/// `AppMemoryMC.must-fail-handed.cfg`.
pub async fn gives_the_server_an_app_leaves_for_memory_none_of_its_deploys(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    shop_beside(store, 688).await;
    calls(store, "srv_2", Some(2048), true).await;
    assert_eq!(hands(store, 6, "128").await, Ok(128));
    assert!(store.book(for_memory("srv_2")).await.unwrap());
    for phase in ["booked", "staged"] {
        for (n, figure) in [(7, "2048"), (7, "512"), (5, "2048")] {
            assert_eq!(hands(store, n, figure).await, Err(NotHanded::Leaves), "{phase}: rev_{n}, {figure}");
        }
        assert!(!settles(store, 6).await, "{phase}: rev_6 is live, and no less is set aside");
        assert_eq!(has(store, "shop").await, (512, by("rev_6", 128)), "{phase}: nothing is written");
        if phase == "booked" {
            takes(store, MoveEvent::Stage).await;
        }
    }
}

/// Of an app with nothing routed, which the claim knows: the store hands it to whoever asks on the target.
pub async fn gives_the_target_of_a_move_for_memory_the_booked_figure(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    leaves_for_memory(store).await;
    assert_eq!(hands_the_target(store, 5, "2048").await, Ok(2048));
    assert_eq!(has(store, "shop").await, (512, by("rev_5", 2048)), "srv_1 has no room for more");
    placed(store, "blog", 688).await;
    let docs = Move {
        project: super::project("docs"),
        memory_mb: 1,
        id: MoveId::parse("mov_2").unwrap(),
        ..drain()
    };
    assert!(!store.book(docs).await.unwrap(), "srv_2 has promised all it has");
}

pub async fn hands_a_deploy_out_as_before_once_a_move_for_memory_has_switched(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    leaves_for_memory(store).await;
    takes(store, MoveEvent::Stage).await;
    takes(store, MoveEvent::Switch).await;
    assert_eq!(hands(store, 5, "2048").await, Err(NotHanded::NotThere), "it has left srv_1");
    assert_eq!(hands_the_target(store, 5, "2048").await, Ok(2048));
    assert_eq!(has(store, "shop").await, (2048, by("rev_5", 2048)));
}

pub async fn hands_a_deploy_out_as_before_once_a_move_for_memory_is_cancelled(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    leaves_for_memory(store).await;
    takes(store, MoveEvent::Cancel).await;
    assert_eq!(hands_the_target(store, 5, "2048").await, Err(NotHanded::NotThere));
    assert_eq!(hands(store, 5, "2048").await, Err(NotHanded::NoRoom { room_mb: 1200 }));
    assert_eq!(hands(store, 5, "1200").await, Ok(1200));
    assert_eq!(has(store, "shop").await, (1200, by("rev_5", 1200)));
}

/// `AppMemoryFailedMC.must-fail-unbooked.cfg`: srv_1 has no room for what srv_2 had booked and built the deploy with.
pub async fn sets_no_booked_figure_aside_for_a_deploy_whose_move_for_memory_was_cancelled(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    leaves_for_memory(store).await;
    assert_eq!(hands_the_target(store, 5, "2048").await, Ok(2048));
    assert!(!settles(store, 5).await, "it is live while the move holds room");
    takes(store, MoveEvent::Cancel).await;
    assert!(!settles(store, 5).await, "nor once the move is cancelled");
    assert_eq!(has(store, "shop").await, (512, by("rev_5", 2048)));
    assert!(owed(store).await.is_empty(), "so no pass looks at it again");
    assert_eq!(hands(store, 6, "1200").await, Ok(1200), "the next deploy is handed out as any");
    assert_eq!(has(store, "shop").await, (1200, by("rev_6", 1200)));
}

/// `Raised` in `specs/tla/SpreadMemory.tla`, on the home that a move for memory brought.
pub async fn a_spread_gets_what_its_home_moved_for_or_leaves_as_the_deploy_is_handed_out(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    spread_store::shop_with(store, 512).await;
    spread_store::serves_on(store, "srv_3", 2048, true).await;
    spread_store::serves_on(store, "srv_4", 2047, true).await;
    calls(store, "srv_2", Some(2048), true).await;
    assert!(store.book(for_memory("srv_2")).await.unwrap());
    takes(store, MoveEvent::Stage).await;
    takes(store, MoveEvent::Switch).await;
    let on = |id: &str, phase, memory_mb| (id.to_owned(), phase, memory_mb);
    let serving = |id| on(id, SpreadPhase::Serving, 512);
    assert_eq!(spread_store::has(store).await, (2048, vec![serving("srv_3"), serving("srv_4")]));

    let wants = spread_store::wants_on("srv_2", 5, "2048");
    let Handed { memory_mb, spreads, .. } = store.hand_memory(&wants, &|_| None).await.unwrap().unwrap();
    let gets = SpreadStep::Gets { server: server("srv_3"), memory_mb: 2048 };
    let ends =
        SpreadStep::Ends { server: server("srv_4"), served: true, needs_mb: 2048, room_mb: Some(2047) };
    assert_eq!((memory_mb, spreads), (2048, vec![gets, ends]));
    let left = vec![on("srv_3", SpreadPhase::Serving, 2048), on("srv_4", SpreadPhase::Leaving, 512)];
    assert_eq!(spread_store::has(store).await, (2048, left));
}
