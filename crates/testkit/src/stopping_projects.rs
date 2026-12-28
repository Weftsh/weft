//! What stopping a project writes (decision 1829, `specs/tla/ProjectStop.tla`). A stop reads the team's servers as well as
//! the project, so each store has a step of its own: its test gives that as `stop(team, name, by, at)`.

use weft_domain::{
    AgentReport, Project, ProjectId, ProjectSlug, RevisionId, ServerId, Standing, Stop, Stopping, TeamId,
    Timestamp,
};
use weft_ports::{ProjectStore, ServerStore};

use crate::project_store::project;

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

async fn calls_in(servers: &impl ServerStore, id: &str, team: &str) {
    let report = AgentReport::new("0.1.0", Some(4096));
    servers.seen(&server(id), &TeamId::parse(team).unwrap(), &report, at(1)).await.unwrap();
}

/// The first stop of a project, waiting for `waits`.
fn first(by: &str, ms: u64, waits: &[&str]) -> Stop {
    let waits = waits.iter().map(|id| server(id)).collect();
    Stop { number: 1, by: by.to_owned(), at: at(ms), starts_with: None, waits }
}

/// The stop kept of the project `id`, whose number is how many there were.
async fn kept(projects: &impl ProjectStore, id: &str) -> Option<Stop> {
    let found = projects.by_id(&ProjectId::parse(id).unwrap()).await.unwrap().unwrap();
    assert!(found.stopped.as_ref().is_none_or(|stop| stop.number == found.stops), "{found:?}");
    found.stopped
}

/// `team_a`'s shop, which never deployed, and its servers srv_a and srv_b: its first stop, by octocat at 10.
async fn shop_stopped(
    projects: &impl ProjectStore,
    servers: &impl ServerStore,
    stop: &impl AsyncFn(&TeamId, &ProjectSlug, &str, Timestamp) -> Stopping,
) -> (Project, Stop) {
    let shop = project("prj_1", "team_a", "shop");
    projects.create(shop.clone()).await.unwrap();
    for id in ["srv_a", "srv_b"] {
        calls_in(servers, id, "team_a").await;
    }
    let stopped = first("octocat", 10, &["srv_a", "srv_b"]);
    assert_eq!(stop(&shop.team, &shop.name, "octocat", at(10)).await, Stopping::Stopped(stopped.clone()));
    assert_eq!(kept(projects, "prj_1").await, Some(stopped.clone()));
    (shop, stopped)
}

/// The model's `placed` and `named`: asking fewer servers than all of the team's makes "stopped" untrue. One that drains
/// may still run something; one that is retired is not the team's any more.
pub async fn asks_every_server_of_the_team_and_no_other(
    projects: &impl ProjectStore,
    servers: &impl ServerStore,
    stop: impl AsyncFn(&TeamId, &ProjectSlug, &str, Timestamp) -> Stopping,
) {
    calls_in(servers, "srv_gone", "team_a").await;
    calls_in(servers, "srv_c", "team_b").await;
    assert!(servers.stand(&server("srv_gone"), Standing::Active, Standing::Draining, false).await.unwrap());
    assert!(servers.retire(&server("srv_gone")).await.unwrap());
    let (shop, _) = shop_stopped(projects, servers, &stop).await;

    assert!(servers.stand(&server("srv_b"), Standing::Active, Standing::Draining, false).await.unwrap());
    projects.start(&shop.id).await.unwrap();
    let Stopping::Stopped(again) = stop(&shop.team, &shop.name, "octocat", at(20)).await else { panic!() };
    assert_eq!(again.waits, first("octocat", 20, &["srv_a", "srv_b"]).waits, "srv_b drains");
}

pub async fn stops_no_other_project(
    projects: &impl ProjectStore,
    servers: &impl ServerStore,
    stop: impl AsyncFn(&TeamId, &ProjectSlug, &str, Timestamp) -> Stopping,
) {
    let (blog, theirs) = (project("prj_2", "team_a", "blog"), project("prj_3", "team_b", "shop"));
    for running in [&blog, &theirs] {
        projects.create(running.clone()).await.unwrap();
    }
    for (team, name) in [("team_a", "none"), ("team_b", "blog")] {
        let (team, name) = (TeamId::parse(team).unwrap(), ProjectSlug::parse(name).unwrap());
        assert_eq!(stop(&team, &name, "octocat", at(9)).await, Stopping::NoProject, "{team} has no {name}");
    }
    shop_stopped(projects, servers, &stop).await;
    assert_eq!((kept(projects, "prj_2").await, kept(projects, "prj_3").await), (None, None));
}

/// The model's `same-stop`: the number moves. Who, when and who is waited for stay, whoever joined or answered since.
pub async fn moves_only_the_number_of_a_project_stopped_again(
    projects: &impl ProjectStore,
    servers: &impl ServerStore,
    stop: impl AsyncFn(&TeamId, &ProjectSlug, &str, Timestamp) -> Stopping,
) {
    let (shop, stopped) = shop_stopped(projects, servers, &stop).await;
    assert!(projects.ended_on(&shop.id, &server("srv_a"), 1).await.unwrap());
    calls_in(servers, "srv_new", "team_a").await;
    let again = Stop { number: 2, waits: [server("srv_b")].into(), ..stopped };
    assert_eq!(stop(&shop.team, &shop.name, "hubot", at(20)).await, Stopping::Again(again.clone()));
    assert_eq!(kept(projects, "prj_1").await, Some(again));
    assert!(!projects.ended_on(&shop.id, &server("srv_b"), 1).await.unwrap(), "a word about the stop before");
}

/// A start leaves the count, so no word about an earlier stop is taken for a later one's.
pub async fn gives_a_stop_after_a_start_the_next_number(
    projects: &impl ProjectStore,
    servers: &impl ServerStore,
    stop: impl AsyncFn(&TeamId, &ProjectSlug, &str, Timestamp) -> Stopping,
) {
    let (shop, _) = shop_stopped(projects, servers, &stop).await;
    assert!(projects.start(&shop.id).await.unwrap());
    assert_eq!(projects.by_id(&shop.id).await.unwrap().unwrap().stops, 1, "also while it runs");
    calls_in(servers, "srv_new", "team_a").await;
    let second = Stop { number: 2, ..first("hubot", 30, &["srv_a", "srv_b", "srv_new"]) };
    assert_eq!(stop(&shop.team, &shop.name, "hubot", at(30)).await, Stopping::Stopped(second.clone()));
    assert_eq!(kept(projects, "prj_1").await, Some(second));
}

/// Whoever stops a project once a deploy was asked for means that deploy too.
pub async fn stops_the_deploy_that_was_to_start_a_project(
    projects: &impl ProjectStore,
    servers: &impl ServerStore,
    stop: impl AsyncFn(&TeamId, &ProjectSlug, &str, Timestamp) -> Stopping,
) {
    let deploy = RevisionId::parse("rev_1").unwrap();
    let mut shop = crate::stopped_project();
    shop.stopped.as_mut().unwrap().starts_with = Some(deploy.clone());
    projects.create(shop.clone()).await.unwrap();
    calls_in(servers, "srv_a", "team_a").await;

    let anew = Stop { number: 3, ..first("hubot", 40, &["srv_a"]) };
    assert_eq!(stop(&shop.team, &shop.name, "hubot", at(40)).await, Stopping::Stopped(anew.clone()));
    assert!(!projects.started_by(&shop.id, &deploy).await.unwrap(), "it was asked for before this stop");
    assert_eq!(kept(projects, "prj_1").await, Some(anew));
}
