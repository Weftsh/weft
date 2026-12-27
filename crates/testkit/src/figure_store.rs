//! The `FigureStore` contract: `weft_testkit::figure_store_contract!((store, guard))`, for a store that keeps servers,
//! placements and moves too (decision 0257). It holds the store to `Hand` and `Settle` in `specs/tla/AppMemory.tla`;
//! the rules' own lines are tested beside them (`weft_domain::app_figure`).

use weft_domain::{
    AgentReport, AppSay, EnvTarget, MemoryFigure, MemoryFigures, Move, MoveCause, MoveEvent, MoveId,
    MovePhase, NotHanded, Placement, ProjectId, RevisionId, Say, Timestamp, Wants,
};
use weft_ports::{MoveStore, ServerStore};

use crate::server_store::{ours, server};

#[path = "figure_store_moving.rs"]
mod moving;
pub use moving::*;

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

fn project(name: &str) -> ProjectId {
    ProjectId::parse(name).unwrap()
}

/// The agent of `id` calls, with `memory_mb`, and says whether it takes memory figures.
async fn calls(store: &impl ServerStore, id: &str, memory_mb: Option<u64>, takes_memory: bool) {
    let report = AgentReport { takes_memory, ..AgentReport::new("0.1.0", memory_mb) };
    assert!(store.seen(&server(id), &ours(), &report, at(100)).await.unwrap());
}

/// `name`'s production, placed on srv_1 with `memory_mb` set aside.
async fn placed(store: &impl ServerStore, name: &str, memory_mb: u64) {
    let (environment, server, placed_at) = (EnvTarget::Production, server("srv_1"), at(2));
    let app = Placement { project: project(name), environment, server, memory_mb, placed_at };
    assert_eq!(store.place(app.clone()).await.unwrap(), Some(app));
}

/// shop with 512 MB set aside on srv_1, whose agent takes figures and which has `free_mb` left beside that.
async fn shop_beside(store: &impl ServerStore, free_mb: u64) {
    calls(store, "srv_1", Some(512 + free_mb), true).await;
    placed(store, "shop", 512).await;
}

/// srv_1 asks for deploy `n` of `name`'s production, made at `n`, whose project says `figure`.
fn wants(name: &str, n: u64, figure: &str) -> Wants {
    let production = MemoryFigure::parse(figure).unwrap();
    Wants {
        project: project(name),
        environment: EnvTarget::Production,
        server: server("srv_1"),
        deploy: RevisionId::parse(&format!("rev_{n}")).unwrap(),
        made_at: at(n),
        figures: MemoryFigures { production, ..MemoryFigures::default() },
    }
}

/// A drain's move of shop's production from srv_1 to srv_2.
fn drain() -> Move {
    Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: ours(),
        project: project("shop"),
        environment: EnvTarget::Production,
        from: server("srv_1"),
        to: server("srv_2"),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: at(5),
        changed_at: at(5),
        names_at: None,
        led_at: None,
        why: None,
    }
}

/// Whether deploy `n` of shop, which is live, changes what is set aside.
async fn settles(store: &impl ServerStore, n: u64) -> bool {
    let Wants { project, environment, deploy, .. } = wants("shop", n, "default");
    store.settle_memory(&project, environment, &deploy).await.unwrap()
}

/// The apps whose figure is still to be set aside.
async fn owed(store: &impl ServerStore) -> Vec<String> {
    let owed = store.figures_owed().await.unwrap();
    owed.iter().map(|app| format!("{} {}: {}", app.project, app.say.deploy, app.say.memory_mb)).collect()
}

/// What deploy `n` of shop is handed out with.
async fn hands(store: &impl ServerStore, n: u64, figure: &str) -> Result<u64, NotHanded> {
    handed(store, &wants("shop", n, figure)).await
}

/// The figure the deploy `wants` names is handed out with.
async fn handed(store: &impl ServerStore, wants: &Wants) -> Result<u64, NotHanded> {
    store.hand_memory(wants, &|_| None).await.unwrap().map(|handed| handed.memory_mb)
}

/// What is set aside for `name`, and the deploy that has the say with its figure.
async fn has(store: &impl ServerStore, name: &str) -> (u64, Option<(String, u64)>) {
    let app = project(name);
    let aside = store.placements_of(std::slice::from_ref(&app)).await.unwrap().remove(0).memory_mb;
    let by = store.says_of(&[app]).await.unwrap().pop().map(|app| app.say);
    (aside, by.map(|say| (say.deploy.to_string(), say.memory_mb)))
}

fn by(deploy: &str, memory_mb: u64) -> Option<(String, u64)> {
    Some((deploy.to_owned(), memory_mb))
}

pub async fn gives_more_in_the_step_that_finds_the_room_and_writes_nothing_without_it(
    store: &(impl ServerStore + MoveStore),
) {
    shop_beside(store, 1535).await;
    assert_eq!(hands(store, 5, "2048").await, Err(NotHanded::NoRoom { room_mb: 2047 }));
    assert_eq!(has(store, "shop").await, (512, None), "nothing is written");
    calls(store, "srv_1", Some(512 + 1536), true).await;
    assert_eq!(hands(store, 5, "2048").await, Ok(2048));
    assert_eq!(has(store, "shop").await, (2048, by("rev_5", 2048)));
}

/// `AppMemoryMC.must-fail-lower-first.cfg`: the version that is live runs with what it has until this one is.
pub async fn sets_nothing_less_aside_as_a_deploy_is_handed_out(store: &(impl ServerStore + MoveStore)) {
    shop_beside(store, 1536).await;
    assert_eq!(hands(store, 5, "128").await, Ok(128));
    assert_eq!(has(store, "shop").await, (512, by("rev_5", 128)));
}

/// `AppMemoryMC.must-fail-booked.cfg`, its half about handing out: the target holds the old figure.
pub async fn gives_an_app_that_a_drain_moves_what_it_has(store: &(impl ServerStore + MoveStore)) {
    shop_beside(store, 4096).await;
    calls(store, "srv_2", Some(4096), true).await;
    assert!(store.book(drain()).await.unwrap());
    assert_eq!(hands(store, 5, "2048").await, Ok(512));
    let on_its_way = Wants { server: server("srv_2"), ..wants("shop", 5, "2048") };
    assert_eq!(handed(store, &on_its_way).await, Ok(512), "it is built there too");
    assert_eq!(has(store, "shop").await, (512, None));
}

/// `AppMemoryMC.must-fail-unlocked.cfg`.
pub async fn of_two_apps_that_want_the_last_room_at_once_one_gets_it(store: &(impl ServerStore + MoveStore)) {
    calls(store, "srv_1", Some(1024 + 1536), true).await;
    placed(store, "shop", 512).await;
    placed(store, "blog", 512).await;
    let asks = [wants("shop", 5, "2048"), wants("blog", 6, "2048")];
    let mut answers = crate::all_at_once(asks.iter().map(|wants| handed(store, wants)).collect()).await;
    answers.sort_by_key(Result::is_err);
    assert_eq!(answers, [Ok(2048), Err(NotHanded::NoRoom { room_mb: 512 })]);
    let aside: u64 = store.placements().await.unwrap().iter().map(|app| app.memory_mb).sum();
    assert_eq!(aside, 2560, "all of srv_1, and no more");
}

pub async fn hands_a_deploy_out_again_with_the_figure_the_setting_says_now(
    store: &(impl ServerStore + MoveStore),
) {
    shop_beside(store, 4096).await;
    assert_eq!(hands(store, 5, "128").await, Ok(128));
    assert_eq!(hands(store, 5, "1024").await, Ok(1024));
    assert_eq!(has(store, "shop").await, (1024, by("rev_5", 1024)));
}

pub async fn an_older_deploy_handed_out_again_leaves_the_say_with_the_newer(
    store: &(impl ServerStore + MoveStore),
) {
    shop_beside(store, 4096).await;
    assert_eq!(hands(store, 5, "128").await, Ok(128));
    assert_eq!(hands(store, 6, "1024").await, Ok(1024));
    assert_eq!(hands(store, 5, "2048").await, Ok(1024), "what is set aside");
    assert_eq!(has(store, "shop").await, (1024, by("rev_6", 1024)));
}

pub async fn a_newer_deploy_has_the_say_also_with_what_is_set_aside_already(
    store: &(impl ServerStore + MoveStore),
) {
    shop_beside(store, 0).await;
    assert_eq!(hands(store, 5, "128").await, Ok(128));
    assert_eq!(hands(store, 6, "512").await, Ok(512));
    assert_eq!(has(store, "shop").await, (512, by("rev_6", 512)));
}

pub async fn an_app_with_nothing_of_its_own_set_has_nobody_with_the_say(
    store: &(impl ServerStore + MoveStore),
) {
    shop_beside(store, 0).await;
    assert_eq!(has(store, "shop").await, (512, None), "as it was placed");
    assert_eq!(hands(store, 5, "default").await, Ok(512));
    assert_eq!(has(store, "shop").await, (512, None));
}

pub async fn an_agent_that_takes_no_figures_is_never_refused_for_room(
    store: &(impl ServerStore + MoveStore),
) {
    calls(store, "srv_1", Some(228), false).await;
    placed(store, "shop", 128).await;
    assert_eq!(hands(store, 5, "128").await, Ok(512), "that agent holds it to 512");
    assert_eq!(has(store, "shop").await, (512, by("rev_5", 512)));
    calls(store, "srv_1", Some(228), true).await;
    assert_eq!(
        hands(store, 6, "1024").await,
        Err(NotHanded::NoRoom { room_mb: 512 }),
        "its new agent may be"
    );
}

pub async fn a_server_that_never_said_its_memory_has_room_for_anything(
    store: &(impl ServerStore + MoveStore),
) {
    calls(store, "srv_1", None, true).await;
    placed(store, "shop", 512).await;
    assert_eq!(hands(store, 5, "65536").await, Ok(65_536));
    assert_eq!(has(store, "shop").await, (65_536, by("rev_5", 65_536)));
}

pub async fn hands_nothing_to_a_server_the_app_is_not_on(store: &(impl ServerStore + MoveStore)) {
    shop_beside(store, 4096).await;
    calls(store, "srv_2", Some(4096), true).await;
    let elsewhere = Wants { server: server("srv_2"), ..wants("shop", 5, "2048") };
    assert_eq!(store.hand_memory(&elsewhere, &|_| None).await.unwrap(), Err(NotHanded::NotThere));
    assert_eq!(
        store.hand_memory(&wants("blog", 5, "2048"), &|_| None).await.unwrap(),
        Err(NotHanded::NotThere)
    );
    let preview = Wants { environment: EnvTarget::Preview, ..wants("shop", 5, "2048") };
    assert_eq!(store.hand_memory(&preview, &|_| None).await.unwrap(), Err(NotHanded::NotThere));
    assert_eq!(has(store, "shop").await, (512, None));
}

pub async fn lists_who_has_the_say_for_the_projects_asked_for(store: &(impl ServerStore + MoveStore)) {
    calls(store, "srv_1", Some(4096), true).await;
    for name in ["shop", "blog", "docs", "quiet"] {
        placed(store, name, 512).await;
    }
    for (n, name) in [(5, "shop"), (6, "blog"), (7, "docs")] {
        assert_eq!(handed(store, &wants(name, n, "128")).await, Ok(128));
    }
    let app = |name: &str, n| {
        let Wants { project, environment, deploy, made_at, .. } = wants(name, n, "128");
        AppSay { project, environment, say: Say { deploy, made_at, memory_mb: 128, own: true } }
    };
    let asked = ["shop", "blog", "quiet", "nowhere"].map(project);
    assert_eq!(store.says_of(&asked).await.unwrap(), [app("blog", 6), app("shop", 5)]);
    assert_eq!(store.says_of(&[]).await.unwrap(), []);
}

pub async fn sets_less_aside_once_the_deploy_with_the_say_is_live(store: &(impl ServerStore + MoveStore)) {
    shop_beside(store, 0).await;
    assert_eq!(hands(store, 5, "128").await, Ok(128));
    assert_eq!((has(store, "shop").await.0, owed(store).await), (512, vec!["shop rev_5: 128".to_owned()]));
    assert!(settles(store, 5).await);
    assert_eq!(has(store, "shop").await, (128, by("rev_5", 128)));
    assert_eq!((settles(store, 5).await, owed(store).await), (false, vec![]), "once");
}

/// `AppMemoryMC.must-fail-late.cfg`.
pub async fn a_live_deploy_without_the_say_changes_nothing(store: &(impl ServerStore + MoveStore)) {
    shop_beside(store, 0).await;
    assert_eq!(hands(store, 5, "128").await, Ok(128));
    assert_eq!(hands(store, 6, "256").await, Ok(256));
    assert!(!settles(store, 5).await);
    assert_eq!(has(store, "shop").await, (512, by("rev_6", 256)));
}

/// `AppMemoryMC.must-fail-booked.cfg`, its half about a deploy that goes live, and `AppMemoryMC.must-fail-once.cfg`:
/// the app is owed it once the move holds no room.
pub async fn sets_nothing_less_aside_while_a_move_holds_room(store: &(impl ServerStore + MoveStore)) {
    shop_beside(store, 0).await;
    calls(store, "srv_2", Some(4096), true).await;
    assert_eq!(hands(store, 5, "128").await, Ok(128));
    assert!(store.book(drain()).await.unwrap());
    assert!(!settles(store, 5).await);
    assert_eq!((has(store, "shop").await, owed(store).await), ((512, by("rev_5", 128)), vec![]));
    assert!(store.advance(&drain().id, MoveEvent::Cancel, at(6), Some("stopped")).await.unwrap());
    assert_eq!(owed(store).await, ["shop rev_5: 128"]);
    assert!(settles(store, 5).await);
    assert_eq!(has(store, "shop").await.0, 128);
}

pub async fn a_figure_that_is_set_aside_already_is_owed_to_nobody(store: &(impl ServerStore + MoveStore)) {
    shop_beside(store, 512).await;
    assert_eq!(hands(store, 5, "1024").await, Ok(1024));
    assert_eq!((settles(store, 5).await, owed(store).await), (false, vec![]));
    assert_eq!(has(store, "shop").await, (1024, by("rev_5", 1024)));
}

pub async fn a_live_deploy_changes_nothing_while_nobody_has_the_say(store: &(impl ServerStore + MoveStore)) {
    assert!(!settles(store, 5).await, "shop is placed nowhere");
    shop_beside(store, 0).await;
    assert_eq!((settles(store, 5).await, owed(store).await), (false, vec![]));
    assert_eq!(has(store, "shop").await, (512, None));
}

pub async fn of_control_planes_that_settle_a_figure_at_once_one_changes_it(
    store: &(impl ServerStore + MoveStore),
) {
    shop_beside(store, 0).await;
    assert_eq!(hands(store, 5, "128").await, Ok(128));
    let changed = crate::all_at_once((0..4).map(|_| settles(store, 5)).collect()).await;
    assert_eq!(changed.into_iter().filter(|changed| *changed).count(), 1);
    assert_eq!(has(store, "shop").await.0, 128);
}

#[macro_export]
macro_rules! figure_store_contract {
    (async $make:expr, $run:path) => {
        mod figure_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(figure_store; async $make, $run;
                gives_more_in_the_step_that_finds_the_room_and_writes_nothing_without_it,
                sets_nothing_less_aside_as_a_deploy_is_handed_out,
                gives_an_app_that_a_drain_moves_what_it_has,
                of_two_apps_that_want_the_last_room_at_once_one_gets_it,
                hands_a_deploy_out_again_with_the_figure_the_setting_says_now,
                an_older_deploy_handed_out_again_leaves_the_say_with_the_newer,
                a_newer_deploy_has_the_say_also_with_what_is_set_aside_already,
                an_app_with_nothing_of_its_own_set_has_nobody_with_the_say,
                an_agent_that_takes_no_figures_is_never_refused_for_room,
                a_server_that_never_said_its_memory_has_room_for_anything,
                hands_nothing_to_a_server_the_app_is_not_on,
                lists_who_has_the_say_for_the_projects_asked_for,
                sets_less_aside_once_the_deploy_with_the_say_is_live,
                a_live_deploy_without_the_say_changes_nothing,
                sets_nothing_less_aside_while_a_move_holds_room,
                a_figure_that_is_set_aside_already_is_owed_to_nobody,
                a_live_deploy_changes_nothing_while_nobody_has_the_say,
                of_control_planes_that_settle_a_figure_at_once_one_changes_it,
                gives_the_server_an_app_leaves_for_memory_none_of_its_deploys,
                gives_the_target_of_a_move_for_memory_the_booked_figure,
                hands_a_deploy_out_as_before_once_a_move_for_memory_has_switched,
                hands_a_deploy_out_as_before_once_a_move_for_memory_is_cancelled,
                sets_no_booked_figure_aside_for_a_deploy_whose_move_for_memory_was_cancelled,
                a_spread_gets_what_its_home_moved_for_or_leaves_as_the_deploy_is_handed_out);
        }
    };
    ($make:expr) => {
        mod figure_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(figure_store; sync $make;
                gives_more_in_the_step_that_finds_the_room_and_writes_nothing_without_it,
                sets_nothing_less_aside_as_a_deploy_is_handed_out,
                gives_an_app_that_a_drain_moves_what_it_has,
                of_two_apps_that_want_the_last_room_at_once_one_gets_it,
                hands_a_deploy_out_again_with_the_figure_the_setting_says_now,
                an_older_deploy_handed_out_again_leaves_the_say_with_the_newer,
                a_newer_deploy_has_the_say_also_with_what_is_set_aside_already,
                an_app_with_nothing_of_its_own_set_has_nobody_with_the_say,
                an_agent_that_takes_no_figures_is_never_refused_for_room,
                a_server_that_never_said_its_memory_has_room_for_anything,
                hands_nothing_to_a_server_the_app_is_not_on,
                lists_who_has_the_say_for_the_projects_asked_for,
                sets_less_aside_once_the_deploy_with_the_say_is_live,
                a_live_deploy_without_the_say_changes_nothing,
                sets_nothing_less_aside_while_a_move_holds_room,
                a_figure_that_is_set_aside_already_is_owed_to_nobody,
                a_live_deploy_changes_nothing_while_nobody_has_the_say,
                of_control_planes_that_settle_a_figure_at_once_one_changes_it,
                gives_the_server_an_app_leaves_for_memory_none_of_its_deploys,
                gives_the_target_of_a_move_for_memory_the_booked_figure,
                hands_a_deploy_out_as_before_once_a_move_for_memory_has_switched,
                hands_a_deploy_out_as_before_once_a_move_for_memory_is_cancelled,
                sets_no_booked_figure_aside_for_a_deploy_whose_move_for_memory_was_cancelled,
                a_spread_gets_what_its_home_moved_for_or_leaves_as_the_deploy_is_handed_out);
        }
    };
}
