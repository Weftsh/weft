//! The `SpreadStore` contract: `weft_testkit::spread_store_contract!((store, guard))`, for a store that keeps
//! servers, placements and moves too (decision 0178, `specs/tla/Spreads.tla`).

use weft_domain::{
    AgentReport, EnvTarget, Placement, ProjectId, Spread, SpreadEvent, SpreadPhase, Standing, TeamId,
    Timestamp,
};
use weft_ports::{MoveStore, ServerStore, SpreadStore};

use crate::server_store::{ours, server, team};

#[path = "spread_store_others.rs"]
mod others;
pub use others::*;
#[path = "spread_store_figures.rs"]
mod figures;
pub use figures::*;

/// Agents that last called at this time or before are quiet; those that called after it are calling.
pub(crate) const CUTOFF: u64 = 50;

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

pub(crate) fn project(name: &str) -> ProjectId {
    ProjectId::parse(name).unwrap()
}

/// The agent of `id` calls at `ms`, saying it has `memory_mb`.
async fn calls(store: &impl ServerStore, id: &str, of: &TeamId, ms: u64, memory_mb: Option<u64>) {
    store.seen(&server(id), of, &AgentReport::new("0.1.0", memory_mb), at(ms)).await.unwrap();
}

async fn placed(store: &impl ServerStore, name: &str, on: &str) {
    let placement = Placement {
        project: project(name),
        environment: EnvTarget::Production,
        server: server(on),
        memory_mb: 512,
        placed_at: at(2),
    };
    assert!(store.place(placement).await.unwrap().is_some_and(|p| p.server == server(on)));
}

/// srv_1, srv_2 and srv_3 of ours calling at 100 with 4 GB each, `shop` placed on srv_1 and `blog` on srv_3.
pub(crate) async fn pool(store: &impl ServerStore) {
    for id in ["srv_1", "srv_2", "srv_3"] {
        calls(store, id, &ours(), 100, Some(4096)).await;
    }
    placed(store, "shop", "srv_1").await;
    placed(store, "blog", "srv_3").await;
}

/// `name`'s production spread to `to`, made at `ms`, as the autoscaler asks for it.
pub(crate) fn spread_of(name: &str, to: &str, ms: u64) -> Spread {
    Spread {
        team: ours(),
        project: project(name),
        server: server(to),
        memory_mb: 512,
        phase: SpreadPhase::Starting,
        made_at: at(ms),
        left_at: None,
    }
}

pub(crate) async fn spread(store: &impl SpreadStore, name: &str, to: &str, ms: u64) -> bool {
    store.spread(spread_of(name, to, ms), at(CUTOFF)).await.unwrap()
}

pub(crate) async fn step(store: &impl SpreadStore, name: &str, on: &str, event: SpreadEvent) -> bool {
    store.advance_spread(&project(name), &server(on), event).await.unwrap()
}

/// The phase of `name`'s spread on `on`, `None` once the store keeps no row for it.
pub(crate) async fn phase(store: &impl SpreadStore, name: &str, on: &str) -> SpreadPhase {
    let all = store.spreads().await.unwrap();
    all.iter()
        .find(|s| s.project == project(name) && s.server == server(on))
        .map_or(SpreadPhase::None, |s| s.phase)
}

async fn left_at(store: &impl SpreadStore, name: &str, on: &str) -> Option<Timestamp> {
    let all = store.spreads().await.unwrap();
    all.iter().find(|s| s.project == project(name) && s.server == server(on)).and_then(|s| s.left_at)
}

pub async fn spreads_a_placed_production_to_another_server_once(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    let asked = Spread { memory_mb: 64, ..spread_of("shop", "srv_2", 5) };
    assert!(store.spread(asked, at(CUTOFF)).await.unwrap());
    assert!(!spread(store, "shop", "srv_2", 6).await, "it runs there already");
    let all = store.spreads().await.unwrap();
    assert_eq!(all.len(), 1);
    let made = &all[0];
    assert_eq!(
        (made.team.as_str(), made.project.as_str(), made.server.as_str()),
        ("team_a", "shop", "srv_2")
    );
    assert_eq!(
        (made.phase, made.memory_mb, made.made_at, made.left_at),
        (SpreadPhase::Starting, 512, at(5), None),
        "it starts, and holds what its home's placement holds"
    );
    assert!(spread(store, "shop", "srv_3", 7).await, "another server");
}

pub async fn spreads_no_app_onto_its_home_or_an_app_placed_nowhere(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    assert!(!spread(store, "shop", "srv_1", 5).await, "srv_1 is its home");
    assert!(!spread(store, "docs", "srv_2", 5).await, "docs is placed nowhere");
    let preview = Placement {
        project: project("docs"),
        environment: EnvTarget::Preview,
        server: server("srv_1"),
        memory_mb: 256,
        placed_at: at(3),
    };
    store.place(preview).await.unwrap();
    assert!(!spread(store, "docs", "srv_2", 5).await, "a preview has no spreads");
    assert!(store.spreads().await.unwrap().is_empty());
}

pub async fn spreads_onto_a_calling_active_server_of_the_teams_alone(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    calls(store, "srv_theirs", &team("team_b"), 100, Some(4096)).await;
    calls(store, "srv_quiet", &ours(), CUTOFF, Some(4096)).await;
    calls(store, "srv_drained", &ours(), 100, Some(4096)).await;
    assert!(store.stand(&server("srv_drained"), Standing::Active, Standing::Draining, false).await.unwrap());
    assert!(!spread(store, "shop", "srv_theirs", 5).await, "another team's");
    assert!(!spread(store, "shop", "srv_unknown", 5).await, "never called in");
    assert!(!spread(store, "shop", "srv_quiet", 5).await, "its agent is quiet");
    assert!(!spread(store, "shop", "srv_drained", 5).await, "it takes no new apps");
    let theirs = Spread { team: team("team_b"), ..spread_of("shop", "srv_theirs", 5) };
    assert!(!store.spread(theirs, at(CUTOFF)).await.unwrap(), "shop's home is not team_b's");
    assert!(store.spreads().await.unwrap().is_empty());
}

pub async fn spreads_onto_room_left_beside_a_servers_apps_and_spreads(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    calls(store, "srv_4", &ours(), 100, Some(1024)).await;
    placed(store, "docs", "srv_4").await;
    assert!(spread(store, "shop", "srv_4", 5).await, "512 MB of 1024 free");
    assert!(!spread(store, "blog", "srv_4", 6).await, "docs and shop's spread fill srv_4");
    assert!(step(store, "shop", "srv_4", SpreadEvent::End).await, "shop's spread ends while it starts");
    assert!(spread(store, "blog", "srv_4", 7).await, "an ended spread holds nothing");
    calls(store, "srv_5", &ours(), 100, None).await;
    placed(store, "docs2", "srv_5").await;
    assert!(
        spread(store, "shop", "srv_5", 8).await,
        "a server that has not said its memory has room for any app"
    );
}

pub async fn spreads_no_app_while_a_move_of_it_or_onto_or_off_the_target_is_under_way(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    calls(store, "srv_4", &ours(), 100, Some(4096)).await;
    let shop_moves = crate::move_store::booking("mov_1", "shop", "srv_1", "srv_4", 5);
    assert!(store.book(shop_moves).await.unwrap());
    assert!(!spread(store, "shop", "srv_2", 6).await, "shop is moving");
    assert!(!spread(store, "blog", "srv_4", 6).await, "srv_4 takes shop");
    assert!(!spread(store, "blog", "srv_1", 6).await, "srv_1 leaves shop");
    assert!(spread(store, "blog", "srv_2", 6).await, "neither blog nor srv_2 takes part");
}

/// Spreads `name` to srv_2 at `ms`, has it serve, then ends it: it leaves.
pub(crate) async fn leaving(store: &impl SpreadStore, name: &str, ms: u64) {
    assert!(spread(store, name, "srv_2", ms).await, "{name} spread to srv_2");
    assert!(step(store, name, "srv_2", SpreadEvent::Serve).await);
    assert!(step(store, name, "srv_2", SpreadEvent::End).await);
}

/// Each of `events` is refused for shop's spread on srv_2 as it stands.
async fn refuses(store: &impl SpreadStore, events: &[SpreadEvent]) {
    for event in events {
        assert!(!step(store, "shop", "srv_2", *event).await, "{event:?}");
    }
}

pub async fn serves_and_ends_a_spread_only_as_its_table_allows(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    assert!(!step(store, "shop", "srv_2", SpreadEvent::Serve).await, "no spread to serve");
    assert!(spread(store, "shop", "srv_2", 5).await);
    refuses(store, &[SpreadEvent::Spread, SpreadEvent::Gone, SpreadEvent::Drop, SpreadEvent::Promote]).await;
    assert!(step(store, "shop", "srv_2", SpreadEvent::Serve).await);
    assert_eq!(phase(store, "shop", "srv_2").await, SpreadPhase::Serving);
    refuses(store, &[SpreadEvent::Serve, SpreadEvent::Gone, SpreadEvent::Drop, SpreadEvent::Promote]).await;
    assert!(step(store, "shop", "srv_2", SpreadEvent::End).await, "a serving spread leaves");
    refuses(store, &[SpreadEvent::End, SpreadEvent::Serve]).await;
    assert_eq!(
        (phase(store, "shop", "srv_2").await, left_at(store, "shop", "srv_2").await),
        (SpreadPhase::Leaving, None)
    );
}

pub async fn ends_a_starting_spread_at_once_and_a_leaving_one_once_its_names_left(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    assert!(spread(store, "shop", "srv_2", 5).await);
    assert!(step(store, "shop", "srv_2", SpreadEvent::End).await);
    assert_eq!(phase(store, "shop", "srv_2").await, SpreadPhase::None, "ended at once while it started");
    leaving(store, "shop", 6).await;
    assert!(!step(store, "shop", "srv_2", SpreadEvent::Gone).await, "the names have not left it yet");
    assert!(shop_names_left(store, 20).await);
    assert!(step(store, "shop", "srv_2", SpreadEvent::Gone).await);
    assert_eq!(phase(store, "shop", "srv_2").await, SpreadPhase::None, "gone, the store keeps no row");
}

async fn shop_names_left(store: &impl SpreadStore, ms: u64) -> bool {
    store.names_left(&project("shop"), &server("srv_2"), at(ms)).await.unwrap()
}

pub async fn records_when_the_names_left_a_spread_once_and_only_while_it_leaves(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) {
    pool(store).await;
    assert!(!shop_names_left(store, 5).await, "no spread");
    assert!(spread(store, "shop", "srv_2", 5).await);
    assert!(!shop_names_left(store, 6).await, "it starts");
    assert!(step(store, "shop", "srv_2", SpreadEvent::Serve).await);
    assert!(!shop_names_left(store, 7).await, "it serves");
    assert!(step(store, "shop", "srv_2", SpreadEvent::End).await);
    assert!(shop_names_left(store, 8).await);
    assert!(!shop_names_left(store, 9).await, "once");
    assert_eq!(left_at(store, "shop", "srv_2").await, Some(at(8)), "the first time is kept");
}

pub async fn drops_the_spreads_on_a_quiet_server_alone(store: &(impl ServerStore + MoveStore + SpreadStore)) {
    pool(store).await;
    assert!(spread(store, "shop", "srv_2", 5).await);
    assert!(spread(store, "blog", "srv_2", 6).await);
    assert!(step(store, "blog", "srv_2", SpreadEvent::Serve).await);
    assert!(spread(store, "shop", "srv_3", 7).await);
    assert_eq!(store.drop_on(&server("srv_2"), at(CUTOFF)).await.unwrap(), 0, "srv_2's agent calls");
    assert_eq!(store.drop_on(&server("srv_9"), at(CUTOFF)).await.unwrap(), 0, "srv_9 is unknown");
    assert_eq!(store.drop_on(&server("srv_2"), at(100)).await.unwrap(), 2, "quiet by a later cutoff");
    let left: Vec<String> = store.spreads().await.unwrap().iter().map(|s| s.server.to_string()).collect();
    assert_eq!(left, ["srv_3"], "only srv_2's");
}

pub async fn lists_spreads_oldest_first(store: &(impl ServerStore + MoveStore + SpreadStore)) {
    pool(store).await;
    placed(store, "docs", "srv_1").await;
    assert!(spread(store, "shop", "srv_2", 9).await);
    assert!(spread(store, "blog", "srv_2", 5).await);
    assert!(spread(store, "docs", "srv_3", 7).await);
    let all: Vec<String> = store.spreads().await.unwrap().iter().map(|s| s.project.to_string()).collect();
    assert_eq!(all, ["blog", "docs", "shop"]);
    let some = store.spreads_of(&[project("shop"), project("blog")]).await.unwrap();
    let some: Vec<String> = some.iter().map(|s| s.project.to_string()).collect();
    assert_eq!(some, ["blog", "shop"], "a team's projects alone, oldest first");
}

pub async fn lists_a_teams_own_spreads_alone(store: &(impl ServerStore + MoveStore + SpreadStore)) {
    pool(store).await;
    let theirs = team("team_b");
    for id in ["srv_4", "srv_5"] {
        calls(store, id, &theirs, 100, Some(4096)).await;
    }
    placed(store, "news", "srv_4").await;
    placed(store, "wiki", "srv_4").await;
    let their = |name: &str, ms: u64| Spread { team: theirs.clone(), ..spread_of(name, "srv_5", ms) };
    assert!(spread(store, "shop", "srv_2", 9).await);
    assert!(store.spread(their("wiki", 8), at(CUTOFF)).await.unwrap());
    assert!(spread(store, "blog", "srv_2", 5).await);
    assert!(store.spread(their("news", 7), at(CUTOFF)).await.unwrap());
    for (of, own) in [(ours(), &["blog", "shop"][..]), (theirs, &["news", "wiki"]), (team("team_c"), &[])] {
        let some = store.spreads_in(&of).await.unwrap();
        let some: Vec<&str> = some.iter().map(|s| s.project.as_str()).collect();
        assert_eq!(some, own, "{of}'s alone, oldest first");
    }
}

#[macro_export]
macro_rules! spread_store_contract {
    (async $make:expr, $run:path) => {
        mod spread_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(spread_store; async $make, $run;
                spreads_a_placed_production_to_another_server_once,
                spreads_no_app_onto_its_home_or_an_app_placed_nowhere,
                spreads_onto_a_calling_active_server_of_the_teams_alone,
                spreads_onto_room_left_beside_a_servers_apps_and_spreads,
                spreads_no_app_while_a_move_of_it_or_onto_or_off_the_target_is_under_way,
                serves_and_ends_a_spread_only_as_its_table_allows,
                ends_a_starting_spread_at_once_and_a_leaving_one_once_its_names_left,
                records_when_the_names_left_a_spread_once_and_only_while_it_leaves,
                drops_the_spreads_on_a_quiet_server_alone,
                lists_spreads_oldest_first,
                lists_a_teams_own_spreads_alone,
                a_drain_ends_a_starting_spread_and_makes_a_serving_one_leave,
                a_drain_leaves_a_leaving_spread_as_it_was_and_an_undrain_brings_none_back,
                retires_no_server_a_spread_runs_on,
                books_no_move_of_an_app_onto_a_server_it_spreads_to,
                fails_over_onto_a_serving_spread_making_it_the_home,
                fails_over_no_app_onto_its_spread_that_starts_or_leaves,
                fails_over_onto_room_counting_what_is_spread_there,
                of_two_spreads_onto_room_for_one_one_lands,
                a_small_apps_spread_sets_aside_its_figure_or_what_an_older_agent_holds_it_to,
                a_large_app_never_spreads_where_an_older_agent_would_give_it_less,
                an_app_with_the_default_spreads_alike_whatever_the_agent,
                a_deploy_sets_more_aside_at_the_home_and_on_every_spread_in_one_step,
                a_spread_without_room_for_more_leaves_or_is_gone_if_it_only_starts,
                a_spread_that_an_older_agent_would_hold_to_less_leaves,
                a_home_without_room_for_more_leaves_its_spreads_as_they_are,
                less_is_set_aside_on_every_server_in_one_step_once_the_deploy_is_live,
                an_older_agents_spread_keeps_the_default_until_that_agent_is_updated,
                a_spread_that_leaves_keeps_what_it_has,
                a_move_that_holds_room_leaves_every_server_as_it_is,
                a_figure_that_came_with_the_homes_new_server_is_not_its_spreads,
                a_spread_with_less_than_its_new_home_gets_as_much_or_leaves_at_the_next_deploy,
                an_older_agents_default_is_the_figure_of_the_deploy_that_lands_there);
        }
    };
    ($make:expr) => {
        mod spread_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(spread_store; sync $make;
                spreads_a_placed_production_to_another_server_once,
                spreads_no_app_onto_its_home_or_an_app_placed_nowhere,
                spreads_onto_a_calling_active_server_of_the_teams_alone,
                spreads_onto_room_left_beside_a_servers_apps_and_spreads,
                spreads_no_app_while_a_move_of_it_or_onto_or_off_the_target_is_under_way,
                serves_and_ends_a_spread_only_as_its_table_allows,
                ends_a_starting_spread_at_once_and_a_leaving_one_once_its_names_left,
                records_when_the_names_left_a_spread_once_and_only_while_it_leaves,
                drops_the_spreads_on_a_quiet_server_alone,
                lists_spreads_oldest_first,
                lists_a_teams_own_spreads_alone,
                a_drain_ends_a_starting_spread_and_makes_a_serving_one_leave,
                a_drain_leaves_a_leaving_spread_as_it_was_and_an_undrain_brings_none_back,
                retires_no_server_a_spread_runs_on,
                books_no_move_of_an_app_onto_a_server_it_spreads_to,
                fails_over_onto_a_serving_spread_making_it_the_home,
                fails_over_no_app_onto_its_spread_that_starts_or_leaves,
                fails_over_onto_room_counting_what_is_spread_there,
                of_two_spreads_onto_room_for_one_one_lands,
                a_small_apps_spread_sets_aside_its_figure_or_what_an_older_agent_holds_it_to,
                a_large_app_never_spreads_where_an_older_agent_would_give_it_less,
                an_app_with_the_default_spreads_alike_whatever_the_agent,
                a_deploy_sets_more_aside_at_the_home_and_on_every_spread_in_one_step,
                a_spread_without_room_for_more_leaves_or_is_gone_if_it_only_starts,
                a_spread_that_an_older_agent_would_hold_to_less_leaves,
                a_home_without_room_for_more_leaves_its_spreads_as_they_are,
                less_is_set_aside_on_every_server_in_one_step_once_the_deploy_is_live,
                an_older_agents_spread_keeps_the_default_until_that_agent_is_updated,
                a_spread_that_leaves_keeps_what_it_has,
                a_move_that_holds_room_leaves_every_server_as_it_is,
                a_figure_that_came_with_the_homes_new_server_is_not_its_spreads,
                a_spread_with_less_than_its_new_home_gets_as_much_or_leaves_at_the_next_deploy,
                an_older_agents_default_is_the_figure_of_the_deploy_that_lands_there);
        }
    };
}
