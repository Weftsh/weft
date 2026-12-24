//! The `ServerStore` contract's cases on room: `place` records an app only where its server still has the memory, and
//! `place_regardless` passes by that check alone. What a move or a spread takes beside is in the `MoveStore` contract's
//! (`move_store_room.rs`).

use weft_domain::{AgentReport, EnvTarget, Placement, Standing, Timestamp};
use weft_ports::ServerStore;

use super::{ours, placement, server};

/// srv_1, whose agent said `memory_mb`, with `docs`'s production of 512 MB placed on it.
async fn runs_docs(store: &impl ServerStore, memory_mb: Option<u64>) -> Placement {
    let report = AgentReport::new("0.1.0", memory_mb);
    assert!(store.seen(&server("srv_1"), &ours(), &report, Timestamp::from_millis(1)).await.unwrap());
    let docs = placement("docs", EnvTarget::Production, "srv_1", 2);
    assert_eq!(store.place(docs.clone()).await.unwrap(), Some(docs.clone()));
    docs
}

/// Two control planes that each read srv_1 with room for one app: the second app finds the first in it.
pub async fn places_an_app_only_where_its_server_has_room(store: &impl ServerStore) {
    let docs = runs_docs(store, Some(600)).await;
    let shop = placement("shop", EnvTarget::Production, "srv_1", 3);
    assert_eq!(store.place(shop.clone()).await.unwrap(), None, "88 MB are left");
    assert_eq!(store.placements().await.unwrap(), std::slice::from_ref(&docs), "and nothing is written");
    let over = Placement { memory_mb: 89, ..shop.clone() };
    assert_eq!(store.place(over).await.unwrap(), None, "a megabyte too many");
    let exact = Placement { memory_mb: 88, ..shop };
    assert_eq!(store.place(exact.clone()).await.unwrap(), Some(exact), "one that fills it exactly fits");
}

pub async fn places_any_app_where_its_server_has_not_said_its_memory(store: &impl ServerStore) {
    runs_docs(store, None).await;
    let shop = placement("shop", EnvTarget::Production, "srv_1", 3);
    let huge = Placement { memory_mb: 1 << 40, ..shop };
    assert_eq!(store.place(huge.clone()).await.unwrap(), Some(huge));
}

pub async fn keeps_a_placement_however_full_its_server_is(store: &impl ServerStore) {
    let docs = runs_docs(store, Some(512)).await;
    let again = Placement { placed_at: Timestamp::from_millis(9), ..docs.clone() };
    assert_eq!(store.place(again.clone()).await.unwrap(), Some(docs.clone()), "docs fills it itself");
    assert_eq!(store.place_regardless(again).await.unwrap(), Some(docs));
}

/// Production goes beside its previews when no server has room (`Placing::place_production`), but never onto a server
/// on its way out.
pub async fn places_regardless_of_room_only_on_an_active_server(store: &impl ServerStore) {
    let docs = runs_docs(store, Some(512)).await;
    let shop = placement("shop", EnvTarget::Production, "srv_1", 3);
    assert_eq!(store.place_regardless(shop.clone()).await.unwrap(), Some(shop.clone()));
    assert!(store.stand(&server("srv_1"), Standing::Active, Standing::Draining, false).await.unwrap());
    let blog = placement("blog", EnvTarget::Production, "srv_1", 4);
    assert_eq!(store.place_regardless(blog).await.unwrap(), None, "srv_1 is draining");
    assert_eq!(store.placements().await.unwrap(), [docs, shop]);
}
