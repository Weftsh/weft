//! A project's routes on a server, read for the project alone and for all servers at once (`routing_project`), are those of
//! the server's own table, in memory and on a real Postgres: a link on another host would take its grant elsewhere.

use weft_domain::{BuildEnd, MoveId, RevisionId, ServerId};
use weft_ports::{Clock, MoveStore, ServerStore};

use super::super::project_list_teams_tests::{Deployed, plane};
use super::super::routing_project::{ProjectReading, routed_of};
use super::super::routing_table::table_for;
use super::super::server_list_teams_tests::OVER;
use super::super::tests;
use super::relay::new_database;
use super::teams;
use crate::state::{AppState, Stores};

/// Holds every project of the team to every table of its servers: how many routes there were, and how many in a move.
async fn as_in_each_table<S: Stores>(deployed: &Deployed<'_, S>, when: &str) -> (usize, usize) {
    let (state, team) = (deployed.team.state, &deployed.team.id);
    let listed = S::project_list(state, team, state.clock.now()).await.unwrap();
    let servers: Vec<ServerId> =
        state.servers.list(team).await.unwrap().into_iter().map(|server| server.id).collect();
    let (mut routes, mut moving) = (0, 0);
    for project in &listed.projects {
        let routed = routed_of(state, team, &project.name).await.ok().unwrap();
        let read = ProjectReading::of(state, &listed, project, routed).await.ok().unwrap();
        for server in &servers {
            let mut table = table_for(state, team, Some(server)).await.ok().unwrap().routes;
            table.retain(|route| route.project == project.id.as_str());
            for route in &mut table {
                // What `routes_on` says it leaves out.
                route.published.clear();
                route.servers.iter_mut().for_each(|other| other.runs.clear());
            }
            routes += table.len();
            moving += table.iter().filter(|route| route.moving.is_some()).count();
            assert_eq!(read.routes_on(server), table, "{} on {server}, {when}", project.name);
        }
    }
    (routes, moving)
}

/// `shop` spread, `blog` moved off a server that forwards its domain, `wiki` taken down, and `docs` through its move.
async fn through_a_move<S: Stores>(state: AppState<S>) {
    let plane = plane(state);
    let deployed = Deployed::of(&plane, "octocat").await;
    Deployed::of(&plane, "hubot").await;
    let state = &plane.0;
    for name in ["blog", "docs"] {
        let project = state.projects().get(&deployed.team.id, &deployed.team.called(name)).await.unwrap().id;
        let newest = state.deployments().list(&project).await.unwrap().revisions.remove(0).id;
        ready(state, &project, &newest).await;
    }
    let mut found = vec![as_in_each_table(&deployed, "booked").await];
    let docs = MoveId::parse("mov_octocat_home").unwrap();
    for step in OVER {
        assert!(state.servers.advance(&docs, step, state.clock.now(), None).await.unwrap(), "{step:?}");
        found.push(as_in_each_table(&deployed, &format!("{step:?}")).await);
    }
    let (over, on_the_way) = found.split_last().unwrap();
    assert!(over.1 > 0, "blog's domain is forwarded still: {found:?}");
    assert!(on_the_way.iter().all(|(all, moving)| all > moving && *moving > over.1), "{found:?}");
}

async fn ready<S: Stores>(state: &AppState<S>, project: &weft_domain::ProjectId, id: &RevisionId) {
    state.deployments().finish(project, id, BuildEnd::Ready, Vec::new(), None, None).await.unwrap();
}

#[tokio::test]
async fn a_projects_routes_are_those_of_each_servers_table_through_a_move_in_memory() {
    through_a_move(tests::state()).await;
}

#[tokio::test]
async fn a_projects_routes_are_those_of_each_servers_table_through_a_move_on_postgres() {
    through_a_move(teams::plane(&new_database("links_routes").await).await).await;
}
