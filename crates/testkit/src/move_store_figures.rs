//! The `MoveStore` contract's cases on how much memory an app has set aside with its new server (decision 0257): what it
//! needs there, booked with its move and written at the switch, and what a failover is told, written with the server.
//! Room is judged for that figure (`MovesMC.must-fail-unbooked.cfg`, `ServerFailoverMC.must-fail-roomless.cfg`). Another
//! figure than it had is from then on that of the deploy with the say too (`Lands` in `specs/tla/AppMemory.tla`).

use weft_domain::{
    AgentReport, EnvTarget, MemoryFigure, MemoryFigures, Move, MoveCause, MoveEvent, Placement, ProjectId,
    RevisionId, Say, Spread, SpreadEvent, SpreadPhase, Wants,
};
use weft_ports::{MoveStore, ServerStore, SpreadStore};

use super::{at, booking, id};
use crate::server_store::{ours, server};

/// The agent of `name` calls at `ms`, with `memory_mb`, and says whether it takes memory figures.
pub(super) async fn calls(store: &impl ServerStore, name: &str, ms: u64, memory_mb: u64, takes_memory: bool) {
    let report = AgentReport { takes_memory, ..AgentReport::new("0.1.0", Some(memory_mb)) };
    assert!(store.seen(&server(name), &ours(), &report, at(ms)).await.unwrap());
}

/// shop's production, placed on srv_1 with `memory_mb` set aside. srv_1 last called at 10.
pub(super) async fn shop_with(store: &impl ServerStore, memory_mb: u64) -> Placement {
    calls(store, "srv_1", 10, 4096, true).await;
    placed(store, "shop", memory_mb).await
}

pub(super) async fn placed(store: &impl ServerStore, name: &str, memory_mb: u64) -> Placement {
    let project = ProjectId::parse(name).unwrap();
    let (environment, server, placed_at) = (EnvTarget::Production, server("srv_1"), at(2));
    let app = Placement { project, environment, server, memory_mb, placed_at };
    store.place(app.clone()).await.unwrap().unwrap()
}

/// Where shop is, and what is set aside for it there.
pub(super) async fn shop_has(store: &impl ServerStore) -> (String, u64) {
    let shop = store.placements().await.unwrap().remove(0);
    (shop.server.to_string(), shop.memory_mb)
}

pub(super) fn on(server: &str, memory_mb: u64) -> (String, u64) {
    (server.to_owned(), memory_mb)
}

/// Whether shop fails over to srv_2 with `memory_mb`, planned while it was as `planned`.
pub(super) async fn fails_over(store: &impl MoveStore, planned: &Placement, memory_mb: u64) -> bool {
    store.fail_over(planned, &server("srv_2"), memory_mb, at(50), at(101), "srv_1 failed").await.unwrap()
}

/// Judged by what is set aside as it is booked: a deploy may have changed that since the move was planned.
pub async fn books_only_what_the_app_needs_on_the_target(store: &(impl ServerStore + MoveStore)) {
    shop_with(store, 2048).await;
    calls(store, "srv_takes", 100, 4096, true).await;
    calls(store, "srv_older", 100, 4096, false).await;
    let books = async |to: &str, memory_mb, cause| {
        let moving = Move { memory_mb, cause, ..booking("mov_1", "shop", "srv_1", to, 5) };
        store.book(moving).await.unwrap()
    };
    assert!(!books("srv_takes", 512, MoveCause::Drain).await, "less than it has, where it may have all");
    assert!(!books("srv_older", 2048, MoveCause::Drain).await, "that agent holds it to 512");
    assert!(!books("srv_older", 512, MoveCause::Autoscaler).await, "the autoscaler gives no app less");
    assert!(store.moving().await.unwrap().is_empty(), "nothing is written");
    assert!(books("srv_older", 512, MoveCause::Drain).await, "a person's drain may");
}

pub async fn a_switch_sets_aside_what_was_booked_and_a_cancel_nothing(
    store: &(impl ServerStore + MoveStore),
) {
    shop_with(store, 2048).await;
    calls(store, "srv_2", 100, 600, false).await;
    let books = async |name: &str| {
        let moving = Move { memory_mb: 512, ..booking(name, "shop", "srv_1", "srv_2", 5) };
        assert!(store.book(moving).await.unwrap(), "{name}");
        assert!(store.advance(&id(name), MoveEvent::Stage, at(6), None).await.unwrap());
        assert_eq!(shop_has(store).await, on("srv_1", 2048), "{name}: it runs there as before");
    };
    books("mov_1").await;
    assert!(store.advance(&id("mov_1"), MoveEvent::Cancel, at(7), Some("no build")).await.unwrap());
    assert_eq!(shop_has(store).await, on("srv_1", 2048));
    books("mov_2").await;
    assert!(store.advance(&id("mov_2"), MoveEvent::Switch, at(8), None).await.unwrap());
    assert_eq!(shop_has(store).await, on("srv_2", 512));
}

pub async fn fails_an_app_over_with_the_figure_it_is_told(store: &(impl ServerStore + MoveStore)) {
    let shop = shop_with(store, 2048).await;
    calls(store, "srv_2", 100, 600, true).await;
    assert!(!fails_over(store, &shop, 601).await, "a megabyte too many");
    assert_eq!(shop_has(store).await, on("srv_1", 2048), "nothing is written");
    assert!(fails_over(store, &shop, 512).await);
    assert_eq!(shop_has(store).await, on("srv_2", 512));
}

/// What was planned is planned again by the next pass. And more than it has is not given without the room for it.
pub async fn fails_no_app_over_whose_figure_changed_since_it_was_planned(
    store: &(impl ServerStore + MoveStore),
) {
    let shop = shop_with(store, 128).await;
    calls(store, "srv_2", 100, 200, false).await;
    assert!(!fails_over(store, &shop, 512).await, "srv_2 has room for the 128 it has, not for 512");
    calls(store, "srv_2", 100, 600, false).await;
    let before = Placement { memory_mb: 2048, ..shop.clone() };
    assert!(!fails_over(store, &before, 512).await, "it has 128 now");
    assert_eq!(shop_has(store).await, on("srv_1", 128), "nothing is written");
    assert!(fails_over(store, &shop, 512).await);
    assert_eq!(shop_has(store).await, on("srv_2", 512));
}

pub async fn a_serving_spreads_room_is_free_for_the_figure_that_takes_its_place(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    let shop = shop_with(store, 1024).await;
    calls(store, "srv_2", 100, 1100, true).await;
    let (project, on_it) = (shop.project.clone(), server("srv_2"));
    let spread = Spread {
        team: ours(),
        project: project.clone(),
        server: on_it.clone(),
        memory_mb: 1024,
        phase: SpreadPhase::Starting,
        made_at: at(3),
        left_at: None,
    };
    assert!(store.spread(spread, at(0)).await.unwrap());
    assert!(store.advance_spread(&project, &on_it, SpreadEvent::Serve).await.unwrap());
    assert!(!fails_over(store, &shop, 1101).await, "more than all of srv_2");
    assert!(fails_over(store, &shop, 512).await);
    assert_eq!(shop_has(store).await, on("srv_2", 512));
    assert!(store.spreads().await.unwrap().is_empty(), "the spread is its home now");
}

/// shop, which a move takes to srv_2, and blog, which fails over to it: both on srv_1 with `memory_mb` set aside. srv_2's
/// agent takes no figures, so it holds each to 512.
async fn shop_and_blog(store: &impl ServerStore, memory_mb: u64) {
    calls(store, "srv_1", 10, 8192, true).await;
    calls(store, "srv_2", 100, 8192, false).await;
    for name in ["shop", "blog"] {
        placed(store, name, memory_mb).await;
    }
}

/// `on` asks for deploy rev_5 of `name`, whose project says `figure`: what it is handed out with.
pub(super) async fn hands(store: &impl ServerStore, name: &str, on: &str, figure: &str) -> u64 {
    let production = MemoryFigure::parse(figure).unwrap();
    let wants = Wants {
        project: ProjectId::parse(name).unwrap(),
        environment: EnvTarget::Production,
        server: server(on),
        deploy: RevisionId::parse("rev_5").unwrap(),
        made_at: at(5),
        figures: MemoryFigures { production, ..MemoryFigures::default() },
    };
    store.hand_memory(&wants, &|_| None).await.unwrap().unwrap().memory_mb
}

/// Where `name` is, what is set aside for it there, and who has the say over it.
pub(super) async fn has(store: &impl ServerStore, name: &str) -> (Placement, Option<Say>) {
    let app = [ProjectId::parse(name).unwrap()];
    let placement = store.placements_of(&app).await.unwrap().remove(0);
    (placement, store.says_of(&app).await.unwrap().pop().map(|app| app.say))
}

/// rev_5 has the say, with `memory_mb` of its `own` or that came with a server.
fn rev_5(memory_mb: u64, own: bool) -> Option<Say> {
    Some(Say { deploy: RevisionId::parse("rev_5").unwrap(), made_at: at(5), memory_mb, own })
}

/// shop's move to srv_2 is booked with 512 and staged, and ends with `event`.
async fn shop_moves(store: &impl MoveStore, event: MoveEvent) {
    assert!(store.book(booking("mov_1", "shop", "srv_1", "srv_2", 5)).await.unwrap());
    for event in [MoveEvent::Stage, event] {
        assert!(store.advance(&id("mov_1"), event, at(6), None).await.unwrap(), "{event:?}");
    }
}

/// shop moves to srv_2 and blog fails over to it, both with 512: who has the say over each then.
async fn both_land_with_512(store: &(impl ServerStore + MoveStore)) -> [Option<Say>; 2] {
    shop_moves(store, MoveEvent::Switch).await;
    let (blog, _) = has(store, "blog").await;
    assert!(fails_over(store, &blog, 512).await);
    let [shop, blog] = [has(store, "shop").await, has(store, "blog").await];
    for (app, _) in [&shop, &blog] {
        assert_eq!((app.server.as_str(), app.memory_mb), ("srv_2", 512), "{}", app.project);
    }
    [shop.1, blog.1]
}

/// `AppMemoryMC.must-fail-restored.cfg`: else a later look sets the 2048 aside again, with no look for room.
pub async fn another_figure_is_kept_with_the_deploy_that_has_the_say(store: &(impl ServerStore + MoveStore)) {
    shop_and_blog(store, 512).await;
    for name in ["shop", "blog"] {
        assert_eq!(hands(store, name, "srv_1", "2048").await, 2048);
        let (app, say) = has(store, name).await;
        assert_eq!((app.memory_mb, say), (2048, rev_5(2048, true)), "{name}");
    }
    assert_eq!(both_land_with_512(store).await, [rev_5(512, false), rev_5(512, false)]);
}

/// The deploy is not live yet, so its 128 is still to be set aside: the app has what it had, and srv_2's agent takes
/// figures now. An older one would hold the deploy to 512 (`crate::spread_store`).
pub async fn the_figure_it_had_leaves_a_deploy_its_own(store: &(impl ServerStore + MoveStore)) {
    shop_and_blog(store, 512).await;
    calls(store, "srv_2", 100, 8192, true).await;
    for name in ["shop", "blog"] {
        assert_eq!(hands(store, name, "srv_1", "128").await, 128);
    }
    assert_eq!(both_land_with_512(store).await, [rev_5(128, true), rev_5(128, true)]);
}

/// Handing a deploy out reads all that is kept of who has the say, and refuses half of it.
pub async fn another_figure_gives_nobody_the_say(store: &(impl ServerStore + MoveStore)) {
    shop_and_blog(store, 2048).await;
    assert_eq!(both_land_with_512(store).await, [None, None]);
    for name in ["shop", "blog"] {
        assert_eq!(hands(store, name, "srv_2", "512").await, 512);
        assert_eq!(has(store, name).await.1, None, "{name}");
    }
}

pub async fn what_does_not_land_leaves_the_say_as_it_was(store: &(impl ServerStore + MoveStore)) {
    shop_and_blog(store, 512).await;
    for name in ["shop", "blog"] {
        assert_eq!(hands(store, name, "srv_1", "2048").await, 2048);
    }
    let before = [has(store, "shop").await, has(store, "blog").await];
    shop_moves(store, MoveEvent::Cancel).await;
    assert!(!fails_over(store, &before[1].0, 8193).await, "more than all of srv_2");
    let planned = Placement { memory_mb: 512, ..before[1].0.clone() };
    assert!(!fails_over(store, &planned, 512).await, "it has 2048 now");
    assert_eq!([has(store, "shop").await, has(store, "blog").await], before);
}
