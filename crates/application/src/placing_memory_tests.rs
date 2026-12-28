//! A new app takes the memory its project says where the agent takes figures, and 512 or 256 MB on one from before them
//! (decision 0257). What it needs on a server and which one it goes to is `weft_domain::Need`'s to say, tested there: here
//! it is that every way to a first placement asks it, and stores what it says.

use std::slice::from_ref;

use weft_domain::memory_moves::NewServerMemory;
use weft_domain::{Job, MemoryFigure, MemoryFigures, NoPlacement, Project};

use super::*;

#[path = "builds_figures_tests.rs"]
mod figures;

/// shop, with a figure for its production and one for its previews.
fn shop(production: &str, previews: &str) -> Project {
    let figure = |text| MemoryFigure::parse(text).unwrap();
    let memory = MemoryFigures { production: figure(production), previews: figure(previews) };
    Project { memory, ..project() }
}

/// `id` calls in with this much memory, and an agent that takes figures or one that does not.
fn calls_in(world: &World, id: &str, memory_mb: u64, takes_memory: bool) {
    let report = AgentReport { takes_memory, ..AgentReport::new("0.5.0", Some(memory_mb)) };
    block_on(world.servers.seen(&server(id), &TeamId::first(), &report, Timestamp::from_millis(0))).unwrap();
}

fn claims(world: &World, shop: &Project, on: &str) -> Option<Job> {
    block_on(world.builds().claim(&server(on), &TeamId::first(), from_ref(shop))).unwrap()
}

/// Where shop's `environment` is placed, and with how much set aside.
fn set_aside(world: &World, environment: EnvTarget) -> Option<(String, u64)> {
    let placements = block_on(world.servers.placements()).unwrap();
    let its = placements.into_iter().find(|p| p.project == project().id && p.environment == environment)?;
    Some((its.server.to_string(), its.memory_mb))
}

fn on(id: &str, memory_mb: u64) -> Option<(String, u64)> {
    Some((id.to_owned(), memory_mb))
}

#[test]
fn a_new_app_is_placed_by_its_own_figure_and_what_it_needs_there_is_set_aside() {
    for (free_mb, takes_memory, placed) in
        [(200, true, on("s1", 128)), (600, false, on("s1", 512)), (200, false, None)]
    {
        let (world, shop) = (World::new(), shop("128", "default"));
        calls_in(&world, "s1", free_mb, takes_memory);
        block_on(world.builds().deploy(&shop, "main", None)).unwrap();
        assert_eq!(claims(&world, &shop, "s1").is_some(), placed.is_some());
        assert_eq!(set_aside(&world, EnvTarget::Production), placed, "{free_mb} MB, figures: {takes_memory}");
    }
}

#[test]
fn a_figure_for_production_leaves_the_previews_theirs() {
    for (branch, environment, memory_mb) in
        [("feature", EnvTarget::Preview, 256), ("main", EnvTarget::Production, 2048)]
    {
        let (world, shop) = (World::new(), shop("2048", "default"));
        calls_in(&world, "s1", 4096, true);
        block_on(world.builds().deploy(&shop, branch, None)).unwrap();
        assert!(claims(&world, &shop, "s1").is_some(), "{branch}");
        assert_eq!(set_aside(&world, environment), on("s1", memory_mb));
    }
}

const NO_ROOM: &str = "no server labelled `prod` has 2048 MB free (the most free is 700 MB)";

#[test]
fn a_dry_run_that_finds_no_room_names_the_apps_own_figure() {
    let (world, shop) = (World::new(), shop("2048", "default"));
    calls_in(&world, "s1", 700, true);
    let plan = block_on(world.builds().plan(&shop, "main", None, from_ref(&shop))).unwrap();
    assert_eq!(plan.server.unwrap_err().to_string(), NO_ROOM);
}

#[test]
fn a_deploy_that_waits_for_room_names_the_apps_own_figure() {
    let (world, shop) = (World::new(), shop("2048", "default"));
    calls_in(&world, "s1", 700, true);
    let (deploy, _) = block_on(world.builds().deploy(&shop, "main", None)).unwrap();
    assert_eq!(claims(&world, &shop, "s1"), None);
    let to = block_on(world.builds().where_to(&TeamId::first(), &[shop])).unwrap();
    assert_eq!(to.nowhere_for(&deploy).unwrap().to_string(), NO_ROOM);
}

/// Its server's agent takes figures, or is from before them, where the app needs 512 MB; or there is one of each.
#[test]
fn a_new_app_too_large_for_a_new_server_says_its_own_figure_whichever_agents_there_are() {
    const TOO_LARGE: &str = "shop needs 2048 MB, and the servers Weft makes in this account have 2000 MB: lower its \
                             memory, or pick a larger size";
    for agents in [&[true][..], &[false], &[true, false]] {
        let (world, shop) = (World::new(), shop("2048", "default"));
        for (id, takes_memory) in ["s1", "s2"].into_iter().zip(agents) {
            calls_in(&world, id, 400, *takes_memory);
        }
        let plan = block_on(world.builds().plan(&shop, "main", None, from_ref(&shop))).unwrap();
        let (app, why) = ((shop.id, EnvTarget::Production), plan.server.unwrap_err());
        let said = |new| plan.to.nowhere_in_words(&app, &why, new);
        assert_eq!(said(Some(NewServerMemory::Reported(2000))), TOO_LARGE, "{why:?}");
        assert_eq!(said(Some(NewServerMemory::Reported(2048))), why.to_string());
        assert_eq!(said(None), why.to_string());
    }
}

#[test]
fn a_new_app_that_waits_for_something_else_than_memory_keeps_its_words() {
    let (world, shop) = (World::new(), shop("2048", "default"));
    let plan = block_on(world.builds().plan(&shop, "main", None, from_ref(&shop))).unwrap();
    let why = plan.server.unwrap_err();
    assert_eq!(why, NoPlacement::NoServers);
    let new = Some(NewServerMemory::Reported(1000));
    assert_eq!(plan.to.nowhere_in_words(&(shop.id, EnvTarget::Production), &why, new), why.to_string());
}

/// s1 has the most room and an agent from before figures, s2 and s3 take them.
#[test]
fn the_server_a_dry_run_names_is_the_one_that_gets_the_app_when_it_asks() {
    for (figure, goes_to, memory_mb) in [("2048", "s2", 2048), ("4096", "s1", 512), ("default", "s1", 512)] {
        let (world, shop) = (World::new(), shop(figure, "default"));
        for (id, free_mb, takes_memory) in [("s1", 8000, false), ("s2", 2100, true), ("s3", 1000, true)] {
            calls_in(&world, id, free_mb, takes_memory);
        }
        let plan = block_on(world.builds().plan(&shop, "main", None, from_ref(&shop))).unwrap();
        assert_eq!(plan.server, Ok(server(goes_to)), "{figure}");
        block_on(world.builds().deploy(&shop, "main", None)).unwrap();
        for other in ["s1", "s2", "s3"].into_iter().filter(|id| *id != goes_to) {
            assert_eq!(claims(&world, &shop, other), None, "{figure}: {other} leaves it to {goes_to}");
        }
        assert!(claims(&world, &shop, goes_to).is_some(), "{figure}");
        assert_eq!(set_aside(&world, EnvTarget::Production), on(goes_to, memory_mb));
    }
}

/// What production has set aside once it is placed for `deployment`, one made as a preview, with 128 MB as its figure.
fn placed_for(world: &World, deployment: &RevisionId) -> Option<(String, u64)> {
    let shop = shop("128", "default");
    let found = block_on(world.builds().deployments().find(&shop.id, deployment)).unwrap();
    block_on(world.builds().place_production(from_ref(&shop), &shop, &found)).unwrap();
    set_aside(world, EnvTarget::Production)
}

#[test]
fn a_production_placed_as_it_is_promoted_takes_its_own_figure() {
    let world = World::new();
    calls_in(&world, "s1", 600, true);
    let preview = preview_on(&world, "s1");
    assert_eq!(placed_for(&world, &preview), on("s1", 128));
}

#[test]
fn a_production_placed_away_from_its_previews_takes_what_it_needs_there() {
    for (takes_memory, memory_mb) in [(true, 128), (false, 512)] {
        let world = World::new();
        calls_in(&world, "s1", 4096, !takes_memory);
        let preview = preview_on(&world, "s1");
        calls_in(&world, "s2", 2048, takes_memory);
        takes_only_previews(&world, "s1");
        assert_eq!(placed_for(&world, &preview), on("s2", memory_mb));
    }
}

/// s1 has 44 MB left beside the previews. A folder goes there without a look at the room.
#[test]
fn a_production_that_goes_with_its_previews_whatever_the_room_takes_what_it_needs_on_their_server() {
    for (takes_memory, memory_mb) in [(true, 128), (false, 512)] {
        for made in [preview_on, folder_on] {
            let world = World::new();
            calls_in(&world, "s1", 300, takes_memory);
            let deployment = made(&world, "s1");
            assert_eq!(placed_for(&world, &deployment), on("s1", memory_mb));
        }
    }
}

#[test]
fn a_production_that_goes_with_previews_on_a_server_the_team_has_no_more_takes_512() {
    for made in [preview_on, folder_on] {
        let world = World::new();
        // Never seen, so it is not among the team's servers, as one that was removed is not.
        let deployment = made(&world, "s1");
        assert_eq!(placed_for(&world, &deployment), on("s1", 512));
    }
}
