//! Apps with less memory than their projects say, whose deploys wait for it (decision 0257): as a team's only reason for a
//! turn, with no move, no drain, no spread and no cloud account, and beside all of those.

use weft_ports::Settings;

use super::*;

/// `shop`, whose production has `aside_mb` set aside on the only server of its team, and whose project says `figure`.
async fn shop(aside_mb: u64, figure: &str) -> (Plane, Project) {
    let state = crate::http::tests::state();
    let production = MemoryFigure::parse(figure).unwrap();
    let memory = MemoryFigures { production, ..Default::default() };
    let shop = Project { memory, ..crate::fixtures::project("shop") };
    state.projects.create(shop.clone()).await.unwrap();
    let (server, now) = (ServerId::parse("srv_1").unwrap(), state.clock.now());
    let report = AgentReport { takes_memory: true, ..AgentReport::new("0.3.0", Some(4_096)) };
    assert!(state.servers.seen(&server, &shop.team, &report, now).await.unwrap());
    let (project, environment) = (shop.id.clone(), EnvTarget::Production);
    let app = Placement { project, environment, server, memory_mb: aside_mb, placed_at: now };
    state.servers.place(app).await.unwrap().unwrap();
    (state, shop)
}

#[tokio::test]
async fn a_deploy_that_waits_for_memory_is_its_teams_only_reason_for_a_turn() {
    let (state, shop) = shop(512, "2048").await;
    assert_eq!(step_every_team(&state).await, [], "no deploy waits");
    state.builds().deploy(&shop, "main", None).await.unwrap();
    let (looked, its) = (look(&state, true).await.unwrap(), BTreeSet::from([shop.team.clone()]));
    assert_eq!((looked.teams, looked.due), (its.clone(), its));
    assert_eq!(step_every_team(&state).await, [(shop.team.clone(), Ok(false))]);

    // Its people take the figure back, and what is set aside is what the deploy needs.
    let mut back = |settings: &mut Settings| {
        settings.memory = MemoryFigures::default();
        true
    };
    state.projects.change_settings(&shop.id, &mut back).await.unwrap().unwrap();
    assert_eq!(step_every_team(&state).await, []);
}

#[tokio::test]
async fn a_deploy_of_an_app_that_has_what_its_project_says_is_no_reason() {
    for (aside_mb, figure) in [(2_048, "2048"), (2_048, "128")] {
        let (state, shop) = shop(aside_mb, figure).await;
        state.builds().deploy(&shop, "main", None).await.unwrap();
        assert_eq!(step_every_team(&state).await, [], "{aside_mb} of {figure}");
    }
}

/// `BookForMemory` in `specs/tla/AppMemory.tla`, by the loop.
#[tokio::test]
async fn a_turn_books_the_move_to_a_server_with_room_and_the_held_claims_look_again() {
    let (state, shop) = shop(512, "2048").await;
    for (id, memory_mb) in [("srv_1", 1_200), ("srv_2", 4_096)] {
        let report = AgentReport { takes_memory: true, ..AgentReport::new("0.3.0", Some(memory_mb)) };
        let server = ServerId::parse(id).unwrap();
        assert!(state.servers.seen(&server, &shop.team, &report, state.clock.now()).await.unwrap());
    }
    state.builds().deploy(&shop, "main", None).await.unwrap();
    let changes = state.changes.subscribe_all();
    assert_eq!(step_every_team(&state).await, [(shop.team.clone(), Ok(true))]);
    assert!(changes.has_changed().unwrap());
    let told = state.activity.recent(&shop.team, 10).await.unwrap().remove(0);
    let why = "its next deploy needs 2048 MB, and srv_1 has room for 1200 MB";
    assert_eq!((&*told.what, &*told.why), ("moving shop's production from srv_1 to srv_2", why));
    assert_eq!(step_every_team(&state).await, [(shop.team, Ok(false))], "once");
}

/// Each pass leaves its autoscaler what it found, in place of what the one before it left, and by team.
#[tokio::test]
async fn a_pass_keeps_the_apps_it_leaves_short_by_team_until_the_next() {
    let (state, shop) = shop(512, "8192").await;
    state.builds().deploy(&shop, "main", None).await.unwrap();
    let kept = |team: &TeamId| -> Vec<String> {
        state
            .without_server
            .still_short
            .of(team)
            .iter()
            .map(|short| short.placed.project.to_string())
            .collect()
    };
    assert!(kept(&shop.team).is_empty());
    step_every_team(&state).await;
    assert_eq!(kept(&shop.team), [shop.id.to_string()]);
    assert!(kept(&TeamId::parse("team_other").unwrap()).is_empty());

    let mut back = |settings: &mut Settings| {
        settings.memory = MemoryFigures::default();
        true
    };
    state.projects.change_settings(&shop.id, &mut back).await.unwrap().unwrap();
    assert_eq!(step_every_team(&state).await, [], "no team has a turn");
    assert!(kept(&shop.team).is_empty());
}

/// For each app of a world, whether its project says more than is set aside, and whether a deploy of it waits then.
pub(super) fn wanted() -> impl Strategy<Value = Vec<Option<bool>>> {
    prop::collection::vec(prop::option::of(any::<bool>()), 5)
}

/// Each of the world's apps that is `wanted` to says all that a server has: room for it alone.
pub(super) async fn want_more(state: &Plane, wanted: &[Option<bool>]) {
    let all = MemoryFigure::parse("65536").unwrap();
    let mut says = |settings: &mut Settings| {
        settings.memory = MemoryFigures { production: all, previews: all };
        true
    };
    for placed in state.servers.placements().await.unwrap() {
        let i: usize = placed.project.as_str().rsplit('-').next().unwrap().parse().unwrap();
        let Some(waits) = wanted[i] else { continue };
        let project = state.projects.change_settings(&placed.project, &mut says).await.unwrap().unwrap();
        if waits {
            let branch = if placed.environment == EnvTarget::Preview { "feature" } else { "main" };
            state.builds().deploy(&project, branch, Some("b".repeat(40))).await.unwrap();
        }
    }
}
