//! A team whose only reason for a turn is a deploy that waits for memory (decision 0257): it has no move, no drain, no
//! spread and no cloud account.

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
