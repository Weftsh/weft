//! The `SpreadStore` contract's cases of what a spread sets aside (decision 0257): the store decides it under its lock,
//! from what the app's home has set aside then and whether the target's agent takes figures, never from what it is told.
//! In `specs/tla/Spreads.tla`, `must-fail-unchecked` spreads where the plane chose without asking again.

use weft_domain::{AgentReport, EnvTarget, Placement};
use weft_ports::{MoveStore, ServerStore, SpreadStore};

use super::{at, calls, project, spread};
use crate::server_store::{ours, server};

/// `shop` placed on srv_1 with `memory_mb` set aside.
async fn home_with(store: &impl ServerStore, memory_mb: u64) {
    calls(store, "srv_1", &ours(), 100, Some(4096)).await;
    let placement = Placement {
        project: project("shop"),
        environment: EnvTarget::Production,
        server: server("srv_1"),
        memory_mb,
        placed_at: at(2),
    };
    assert!(store.place(placement).await.unwrap().is_some_and(|p| p.memory_mb == memory_mb));
}

/// What `shop`'s spread to a server with `free_mb` free sets aside there; `None` where the store refuses it. The
/// autoscaler asks with 512 each time (`spread_of`).
async fn sets_aside(
    store: &(impl ServerStore + SpreadStore),
    to: &str,
    takes_memory: bool,
    free_mb: Option<u64>,
) -> Option<u64> {
    let report = AgentReport { takes_memory, ..AgentReport::new("0.1.0", free_mb) };
    store.seen(&server(to), &ours(), &report, at(100)).await.unwrap();
    let taken = spread(store, "shop", to, 5).await;
    let all = store.spreads().await.unwrap();
    let kept = all.iter().find(|s| s.server == server(to)).map(|s| s.memory_mb);
    assert_eq!(kept.is_some(), taken, "{to}");
    kept
}

pub async fn a_small_apps_spread_sets_aside_its_figure_or_what_an_older_agent_holds_it_to(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    home_with(store, 128).await;
    assert_eq!(sets_aside(store, "srv_new", true, Some(200)).await, Some(128));
    assert_eq!(sets_aside(store, "srv_new_full", true, Some(127)).await, None);
    assert_eq!(sets_aside(store, "srv_old", false, Some(600)).await, Some(512));
    assert_eq!(sets_aside(store, "srv_old_full", false, Some(200)).await, None, "it needs 512 there");
}

pub async fn a_large_app_never_spreads_where_an_older_agent_would_give_it_less(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    home_with(store, 2048).await;
    assert_eq!(sets_aside(store, "srv_old", false, Some(3000)).await, None);
    assert_eq!(sets_aside(store, "srv_untold", false, None).await, None, "nor where its memory is not known");
    assert_eq!(sets_aside(store, "srv_new_full", true, Some(2047)).await, None);
    assert_eq!(sets_aside(store, "srv_new", true, Some(2100)).await, Some(2048));
}

pub async fn an_app_with_the_default_spreads_alike_whatever_the_agent(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    home_with(store, 512).await;
    for (takes_memory, roomy, full) in [(true, "srv_new", "srv_new_full"), (false, "srv_old", "srv_old_full")]
    {
        assert_eq!(sets_aside(store, roomy, takes_memory, Some(512)).await, Some(512));
        assert_eq!(sets_aside(store, full, takes_memory, Some(511)).await, None);
    }
}
