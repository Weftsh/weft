//! The `SpreadStore` contract's cases of what a spread sets aside (decision 0257): the store decides it under its lock,
//! from what the app's home has set aside then and whether the target's agent takes figures, never from what it is told.
//! In `specs/tla/Spreads.tla`, `must-fail-unchecked` spreads where the plane chose without asking again. And its cases of
//! what a deploy changes of that (decision 1028), which hold it to `specs/tla/SpreadMemory.tla`.

use weft_domain::{
    AgentReport, EnvTarget, Handed, MemoryFigure, MemoryFigures, Move, MoveCause, MoveEvent, MoveId,
    MovePhase, NotHanded, Placement, RevisionId, SpreadEvent, SpreadPhase, SpreadStep, Wants,
};
use weft_ports::{MoveStore, ServerStore, SpreadStore};

use super::{CUTOFF, at, calls, project, spread, step};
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

/// The agent of `id` calls, with `memory_mb`, and says whether it takes memory figures.
async fn says(store: &impl ServerStore, id: &str, memory_mb: u64, takes_memory: bool) {
    let report = AgentReport { takes_memory, ..AgentReport::new("0.1.0", Some(memory_mb)) };
    store.seen(&server(id), &ours(), &report, at(100)).await.unwrap();
}

/// `shop` on srv_1, whose agent takes figures and last called before the cutoff, with `memory_mb` set aside of 4096.
pub(crate) async fn shop_with(store: &impl ServerStore, memory_mb: u64) {
    let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(4096)) };
    store.seen(&server("srv_1"), &ours(), &report, at(10)).await.unwrap();
    let (project, environment, server) = (project("shop"), EnvTarget::Production, server("srv_1"));
    let app = Placement { project, environment, server, memory_mb, placed_at: at(2) };
    assert!(store.place(app).await.unwrap().is_some());
}

/// `shop` spreads to `on`, which has `memory_mb` in all, and serves there.
pub(crate) async fn serves_on(
    store: &(impl ServerStore + SpreadStore),
    on: &str,
    memory_mb: u64,
    takes_memory: bool,
) {
    says(store, on, memory_mb, takes_memory).await;
    assert!(spread(store, "shop", on, 5).await, "{on}");
    assert!(step(store, "shop", on, SpreadEvent::Serve).await, "{on}");
}

/// `on` asks for deploy `n` of `shop`, made at `n`, whose project says `figure`.
pub(crate) fn wants_on(on: &str, n: u64, figure: &str) -> Wants {
    let production = MemoryFigure::parse(figure).unwrap();
    Wants {
        project: project("shop"),
        environment: EnvTarget::Production,
        server: server(on),
        deploy: deploy(n),
        made_at: at(n),
        figures: MemoryFigures { production, ..MemoryFigures::default() },
    }
}

/// What that deploy is handed out with, and what it changes of the spreads.
async fn hands_on(
    store: &impl ServerStore,
    on: &str,
    n: u64,
    figure: &str,
) -> Result<(u64, Vec<SpreadStep>), NotHanded> {
    let handed = store.hand_memory(&wants_on(on, n, figure), &|_| None).await.unwrap();
    handed.map(|Handed { memory_mb, spreads, .. }| (memory_mb, spreads))
}

fn deploy(n: u64) -> RevisionId {
    RevisionId::parse(&format!("rev_{n}")).unwrap()
}

/// Deploy `n` is live: whether that changes what is set aside, which it does where the store said it is owed.
async fn settles(store: &impl ServerStore, n: u64) -> bool {
    let owed = store.figures_owed().await.unwrap();
    let changed = store.settle_memory(&project("shop"), EnvTarget::Production, &deploy(n)).await.unwrap();
    assert_eq!(owed.iter().any(|app| app.say.deploy == deploy(n)), changed, "owed: {owed:?}");
    changed
}

/// What `shop` has set aside on each server, its home first, then each spread's by server, with its phase.
pub(crate) async fn has(store: &(impl ServerStore + SpreadStore)) -> (u64, Vec<(String, SpreadPhase, u64)>) {
    let home = store.placements_of(&[project("shop")]).await.unwrap().remove(0).memory_mb;
    let mut spreads = store.spreads().await.unwrap();
    spreads.sort_by(|a, b| a.server.cmp(&b.server));
    (home, spreads.into_iter().map(|s| (s.server.to_string(), s.phase, s.memory_mb)).collect())
}

pub(crate) fn on(server: &str, phase: SpreadPhase, memory_mb: u64) -> (String, SpreadPhase, u64) {
    (server.to_owned(), phase, memory_mb)
}

fn gets(on: &str, memory_mb: u64) -> SpreadStep {
    SpreadStep::Gets { server: server(on), memory_mb }
}

fn ends(on: &str, served: bool, needs_mb: u64, room_mb: Option<u64>) -> SpreadStep {
    SpreadStep::Ends { server: server(on), served, needs_mb, room_mb }
}

/// `SpreadMemoryMC.must-fail-apart.cfg`.
pub async fn a_deploy_sets_more_aside_at_the_home_and_on_every_spread_in_one_step(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    shop_with(store, 512).await;
    serves_on(store, "srv_2", 2048, true).await;
    says(store, "srv_3", 2048, true).await;
    assert!(spread(store, "shop", "srv_3", 6).await);
    let steps = vec![gets("srv_2", 2048), gets("srv_3", 2048)];
    assert_eq!(hands_on(store, "srv_1", 5, "2048").await, Ok((2048, steps)), "all of each");
    let both = vec![on("srv_2", SpreadPhase::Serving, 2048), on("srv_3", SpreadPhase::Starting, 2048)];
    assert_eq!(has(store).await, (2048, both));
}

/// `SpreadMemoryMC.must-fail-stays.cfg`, and `must-fail-ends`: srv_4 has the room, and keeps its spread.
pub async fn a_spread_without_room_for_more_leaves_or_is_gone_if_it_only_starts(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    shop_with(store, 512).await;
    serves_on(store, "srv_2", 2047, true).await;
    says(store, "srv_3", 2047, true).await;
    assert!(spread(store, "shop", "srv_3", 6).await);
    serves_on(store, "srv_4", 2048, true).await;
    let steps = vec![
        ends("srv_2", true, 2048, Some(2047)),
        ends("srv_3", false, 2048, Some(2047)),
        gets("srv_4", 2048),
    ];
    assert_eq!(hands_on(store, "srv_1", 5, "2048").await, Ok((2048, steps)));
    let left = vec![on("srv_2", SpreadPhase::Leaving, 512), on("srv_4", SpreadPhase::Serving, 2048)];
    assert_eq!(has(store).await, (2048, left));
    assert!(!step(store, "shop", "srv_2", SpreadEvent::Gone).await, "its names have not left it");
    assert!(store.names_left(&project("shop"), &server("srv_2"), at(7)).await.unwrap());
    assert!(step(store, "shop", "srv_2", SpreadEvent::Gone).await, "as every spread that leaves");
}

pub async fn a_spread_that_an_older_agent_would_hold_to_less_leaves(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    shop_with(store, 512).await;
    serves_on(store, "srv_2", 4096, false).await;
    let steps = vec![ends("srv_2", true, 2048, None)];
    assert_eq!(hands_on(store, "srv_1", 5, "2048").await, Ok((2048, steps)));
    assert_eq!(has(store).await, (2048, vec![on("srv_2", SpreadPhase::Leaving, 512)]));
}

pub async fn a_home_without_room_for_more_leaves_its_spreads_as_they_are(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    shop_with(store, 512).await;
    serves_on(store, "srv_2", 512, true).await;
    let refused = Err(NotHanded::NoRoom { room_mb: 4096 });
    assert_eq!(hands_on(store, "srv_1", 5, "4097").await, refused);
    assert_eq!(has(store).await, (512, vec![on("srv_2", SpreadPhase::Serving, 512)]));
}

/// `SpreadMemoryMC.must-fail-shrinks.cfg`, `must-fail-leftover` and, for srv_3, `must-fail-serves`.
pub async fn less_is_set_aside_on_every_server_in_one_step_once_the_deploy_is_live(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    shop_with(store, 512).await;
    serves_on(store, "srv_2", 512, true).await;
    says(store, "srv_3", 512, true).await;
    assert!(spread(store, "shop", "srv_3", 6).await);
    assert_eq!(hands_on(store, "srv_1", 5, "128").await, Ok((128, vec![])));
    let each = |mb| vec![on("srv_2", SpreadPhase::Serving, mb), on("srv_3", SpreadPhase::Starting, mb)];
    assert_eq!(has(store).await, (512, each(512)), "until it is live");
    assert!(settles(store, 5).await);
    assert_eq!(has(store).await, (128, each(128)));
    assert!(!settles(store, 5).await, "once");
}

pub async fn an_older_agents_spread_keeps_the_default_until_that_agent_is_updated(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    shop_with(store, 512).await;
    serves_on(store, "srv_2", 512, false).await;
    assert_eq!(hands_on(store, "srv_1", 5, "128").await, Ok((128, vec![])));
    assert!(settles(store, 5).await, "at the home");
    assert_eq!(has(store).await, (128, vec![on("srv_2", SpreadPhase::Serving, 512)]));
    assert_eq!(hands_on(store, "srv_1", 6, "256").await, Ok((256, vec![])));
    assert!(!settles(store, 6).await);
    assert_eq!(has(store).await, (256, vec![on("srv_2", SpreadPhase::Serving, 512)]), "it goes on serving");
    says(store, "srv_2", 512, true).await;
    assert!(settles(store, 6).await);
    assert_eq!(has(store).await, (256, vec![on("srv_2", SpreadPhase::Serving, 256)]));
}

pub async fn a_spread_that_leaves_keeps_what_it_has(store: &(impl ServerStore + MoveStore + SpreadStore)) {
    shop_with(store, 512).await;
    serves_on(store, "srv_2", 4096, true).await;
    assert!(step(store, "shop", "srv_2", SpreadEvent::End).await);
    let as_it_was = vec![on("srv_2", SpreadPhase::Leaving, 512)];
    assert_eq!(hands_on(store, "srv_1", 5, "2048").await, Ok((2048, vec![])));
    assert_eq!(has(store).await, (2048, as_it_was.clone()));
    assert_eq!(hands_on(store, "srv_1", 6, "128").await, Ok((128, vec![])));
    assert!(settles(store, 6).await);
    assert_eq!(has(store).await, (128, as_it_was));
}

pub async fn a_move_that_holds_room_leaves_every_server_as_it_is(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    shop_with(store, 512).await;
    serves_on(store, "srv_2", 4096, true).await;
    says(store, "srv_3", 4096, true).await;
    assert_eq!(hands_on(store, "srv_1", 5, "128").await, Ok((128, vec![])));
    let drain = Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: ours(),
        project: project("shop"),
        environment: EnvTarget::Production,
        from: server("srv_1"),
        to: server("srv_3"),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: at(6),
        changed_at: at(6),
        names_at: None,
        led_at: None,
        why: None,
    };
    let id = drain.id.clone();
    assert!(store.book(drain).await.unwrap());
    let as_it_was = (512, vec![on("srv_2", SpreadPhase::Serving, 512)]);
    assert!(!settles(store, 5).await);
    assert_eq!(hands_on(store, "srv_1", 6, "2048").await, Ok((512, vec![])));
    assert_eq!(has(store).await, as_it_was);
    assert!(store.advance(&id, MoveEvent::Cancel, at(7), None).await.unwrap());
    assert_eq!(hands_on(store, "srv_1", 7, "2048").await, Ok((2048, vec![gets("srv_2", 2048)])));
}

/// srv_1 failed: `shop`, which has `had_mb`, is on srv_3 from now on, whose agent takes figures or does not, with 512.
async fn fails_over(store: &(impl ServerStore + MoveStore), had_mb: u64, takes_memory: bool) {
    says(store, "srv_3", 4096, takes_memory).await;
    let failed = store.placements_of(&[project("shop")]).await.unwrap().remove(0);
    assert_eq!(failed.memory_mb, had_mb);
    let moved = store.fail_over(&failed, &server("srv_3"), 512, at(CUTOFF), at(101), "srv_1 failed").await;
    assert!(moved.unwrap());
}

/// `SpreadMemoryMC.must-fail-landed.cfg` and `must-fail-keeps`, and then `must-fail-forgets`.
pub async fn a_figure_that_came_with_the_homes_new_server_is_not_its_spreads(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    shop_with(store, 512).await;
    serves_on(store, "srv_2", 4096, true).await;
    assert_eq!(hands_on(store, "srv_1", 5, "2048").await, Ok((2048, vec![gets("srv_2", 2048)])));
    fails_over(store, 2048, true).await;
    assert!(!settles(store, 5).await, "no deploy asked for less");
    assert_eq!(has(store).await, (512, vec![on("srv_2", SpreadPhase::Serving, 2048)]));
    assert_eq!(hands_on(store, "srv_3", 6, "512").await, Ok((512, vec![])));
    assert!(settles(store, 6).await, "this one did");
    assert_eq!(has(store).await, (512, vec![on("srv_2", SpreadPhase::Serving, 512)]));
}

pub async fn a_spread_with_less_than_its_new_home_gets_as_much_or_leaves_at_the_next_deploy(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    shop_with(store, 128).await;
    serves_on(store, "srv_2", 512, true).await;
    serves_on(store, "srv_4", 511, true).await;
    fails_over(store, 128, false).await;
    let serving = |id: &str| on(id, SpreadPhase::Serving, 128);
    assert_eq!(has(store).await, (512, vec![serving("srv_2"), serving("srv_4")]));
    let steps = vec![gets("srv_2", 512), ends("srv_4", true, 512, Some(511))];
    assert_eq!(hands_on(store, "srv_3", 5, "128").await, Ok((512, steps)));
    let left = vec![on("srv_2", SpreadPhase::Serving, 512), on("srv_4", SpreadPhase::Leaving, 128)];
    assert_eq!(has(store).await, (512, left));
}

/// The deploy with 128 of its own is not live yet, and 512 is what both servers set aside.
pub async fn an_older_agents_default_is_the_figure_of_the_deploy_that_lands_there(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    shop_with(store, 512).await;
    serves_on(store, "srv_2", 4096, true).await;
    assert_eq!(hands_on(store, "srv_1", 5, "128").await, Ok((128, vec![])));
    fails_over(store, 512, false).await;
    let say = store.says_of(&[project("shop")]).await.unwrap().remove(0).say;
    assert_eq!((say.deploy, say.memory_mb, say.own), (deploy(5), 512, false));
    assert!(!settles(store, 5).await);
    assert_eq!(has(store).await, (512, vec![on("srv_2", SpreadPhase::Serving, 512)]));
}
