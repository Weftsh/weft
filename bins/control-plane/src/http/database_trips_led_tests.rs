//! What it costs to find which moving apps may have their visitors led to their new server (decision 0071): the names of
//! fourteen in as many statements as of one, on every turn of the loop and every word of that server for as long as
//! they wait. And that each is led by its own names alone, as `specs/tla/MovedCertificates.tla` has it.

use weft_application::LedBy;
use weft_domain::{
    AgentReport, CustomDomain, EnvTarget, Move, MoveCause, MoveEvent, MoveId, MovePhase, OurDomains,
    Placement, ProductionAlias, ProjectId, Revision, RevisionStatus, SaidTls, ServerApps, ServerId,
    ServerTls, TeamId, app_names,
};
use weft_ports::{
    AppStateStore as _, Clock as _, DeploymentStore as _, DomainStore as _, MoveStore as _,
    ProjectStore as _, ServerStore as _,
};
use weft_testkit::{deployment_store::revision, project_store::project};

use super::super::MOST_CALLS;
use super::super::relay::{Relay, Trip, new_database, run};
use super::super::teams::plane;
use super::fifty_apps_on;
use crate::http::lead_moves;
use crate::state::{AppState, Postgres};

fn prj(i: usize) -> ProjectId {
    ProjectId::parse(&format!("prj_{i}")).unwrap()
}

fn mov(i: usize) -> MoveId {
    MoveId::parse(&format!("mov_{i}")).unwrap()
}

/// The custom domain of the app `i`.
fn own(i: usize) -> String {
    format!("app-{i}.example")
}

async fn add_domain(state: &AppState<Postgres>, project: &ProjectId, domain: &str) {
    state.custom_domains.add(project, &CustomDomain::parse(domain, &[]).unwrap()).await.unwrap();
}

/// `server` calls in, and says that it has a certificate for each of `hosts` and for nothing else.
async fn says(state: &AppState<Postgres>, server: &str, hosts: &[String]) {
    let (team, server, at) = (TeamId::first(), ServerId::parse(server).unwrap(), state.clock.now());
    let report = AgentReport::new("0.3.0", Some(65_536));
    assert!(state.servers.seen(&server, &team, &report, at).await.unwrap());
    let active = |host: &String| {
        let not_after = Some(u64::MAX);
        SaidTls { host: host.clone(), state: "active".to_owned(), not_after, ..SaidTls::default() }
    };
    let tls = ServerTls::held(hosts.iter().map(active));
    state.app_states.record(&team, ServerApps { server, at, apps: Vec::new(), tls }).await.unwrap();
}

/// Moves `app` of the project `of` off srv_1 onto srv_2, where it runs now: its visitors are still to be led there.
async fn switched(state: &AppState<Postgres>, id: usize, of: usize, app: EnvTarget) {
    let [from, to] = ["srv_1", "srv_2"].map(|id| ServerId::parse(id).unwrap());
    let now = state.clock.now();
    let memory_mb = if app == EnvTarget::Preview { 256 } else { 512 };
    if app == EnvTarget::Preview {
        let server = from.clone();
        let previews = Placement { project: prj(of), environment: app, server, memory_mb, placed_at: now };
        assert!(state.servers.place(previews).await.unwrap().is_some());
    }
    let booking = Move {
        id: mov(id),
        team: TeamId::first(),
        project: prj(of),
        environment: app,
        from,
        to,
        memory_mb,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: now,
        changed_at: now,
        names_at: None,
        led_at: None,
        why: None,
    };
    assert!(state.servers.book(booking).await.unwrap(), "mov_{id}");
    for event in [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start] {
        assert!(state.servers.advance(&mov(id), event, now, None).await.unwrap(), "mov_{id}: {event:?}");
    }
}

/// The loop's look at the first team's moves: whether it led any.
async fn leads(state: &AppState<Postgres>) -> bool {
    lead_moves(state, &TeamId::first(), None, LedBy::Anything).await.unwrap()
}

/// Which of the moves `mov_0` to `mov_<of - 1>` still wait.
async fn waiting(state: &AppState<Postgres>, of: usize) -> Vec<usize> {
    let mut waiting = Vec::new();
    for i in 0..of {
        if state.servers.find_move(&mov(i)).await.unwrap().unwrap().waits_to_be_led() {
            waiting.push(i);
        }
    }
    waiting
}

/// The trips of a look that leads nobody.
async fn trips(relay: &Relay, state: &AppState<Postgres>) -> Vec<Trip> {
    let kept = state.servers.shares().kept();
    for _ in 0..MOST_CALLS {
        relay.take();
        assert!(!leads(state).await);
        relay.all_given_back(kept).await;
        let made = relay.take();
        if !made.prepares() {
            return made.trips;
        }
    }
    panic!("still prepares a statement after {MOST_CALLS} looks");
}

#[tokio::test]
async fn fourteen_moves_that_wait_for_a_certificate_cost_as_many_statements_as_one_and_each_has_its_own_names()
 {
    let relay = Relay::to(&new_database("led").await).await;
    let state = plane(&relay.url).await;
    fifty_apps_on(&state, "srv_1").await;
    let theirs = project("prj_theirs", "team_theirs", "theirs");
    state.projects.create(theirs.clone()).await.unwrap();
    add_domain(&state, &theirs.id, "theirs.example").await;
    let mut names: Vec<String> = (0..14).map(own).collect();
    for (i, name) in names.iter().enumerate() {
        add_domain(&state, &prj(i), name).await;
    }
    names.push("theirs.example".to_owned());
    says(&state, "srv_1", &names).await;
    says(&state, "srv_2", &[]).await;

    switched(&state, 0, 0, EnvTarget::Production).await;
    let one = trips(&relay, &state).await;
    for i in 1..14 {
        switched(&state, i, i, EnvTarget::Production).await;
    }
    assert_eq!(trips(&relay, &state).await, one);
    assert_eq!(waiting(&state, 14).await, Vec::from_iter(0..14));

    // srv_2 lacks one app's certificate, and that of another team's name, which no move of this team waits for.
    names.retain(|name| *name != own(3) && name != "theirs.example");
    says(&state, "srv_2", &names).await;
    assert!(leads(&state).await);
    assert_eq!(waiting(&state, 14).await, [3]);

    // Its project is gone, and so are its names: srv_1 has a certificate for none of them.
    run(&relay.url, "DELETE FROM projects WHERE id = 'prj_3'").await;
    assert!(!leads(&state).await, "srv_1's word may be from before the switch");
    run(&relay.url, "UPDATE moves SET changed_at = changed_at - 60000 WHERE id = 'mov_3'").await;
    assert!(leads(&state).await);
    assert_eq!(waiting(&state, 14).await, [0; 0]);
}

/// One project whose production, rolled back, and previews move at once.
#[tokio::test]
async fn a_production_and_the_previews_of_one_project_each_wait_for_their_own_names() {
    let database = new_database("led_names").await;
    let state = plane(&database).await;
    fifty_apps_on(&state, "srv_1").await;
    let newer = revision("rev_newer", "prj_0", RevisionStatus::Ready, 2);
    let fix = Revision {
        branch: "fix".to_owned(),
        environment: EnvTarget::Preview,
        ..revision("rev_fix", "prj_0", RevisionStatus::Ready, 3)
    };
    let live = revision("rev_0", "prj_0", RevisionStatus::Ready, 1);
    let mut alias = ProductionAlias::default();
    alias.promote(&live.id, RevisionStatus::Ready, 0).unwrap();
    state.deployments.save_alias(&prj(0), &alias, 0).await.unwrap();
    for made in [&newer, &fix] {
        state.deployments.add_revision(made.clone()).await.unwrap();
    }
    add_domain(&state, &prj(0), &own(0)).await;
    let slug = project("prj_0", TeamId::first().as_str(), "app-0").name;
    let ours = OurDomains { platform: &state.domains.platform, previews: &state.domains.previews };
    let given = app_names(&slug, &prj(0), Some(&live.id), &[fix, newer, live.clone()], ours);
    let (previews, production): (Vec<_>, Vec<_>) =
        given.into_iter().partition(|name| name.runs_as == EnvTarget::Preview);
    let [previews, mut production] =
        [previews, production].map(|names| names.into_iter().map(|n| n.host).collect::<Vec<_>>());
    production.push(own(0));
    assert_eq!((previews.len(), production.len()), (1, 3), "{previews:?}, {production:?}");

    says(&state, "srv_1", &[previews.clone(), production.clone()].concat()).await;
    says(&state, "srv_2", &[]).await;
    switched(&state, 0, 0, EnvTarget::Preview).await;
    switched(&state, 1, 0, EnvTarget::Production).await;
    assert!(!leads(&state).await);

    // What cannot be read is not "no name": nobody is led, not even the previews, which have no custom domain.
    says(&state, "srv_2", &[previews.clone(), production.clone()].concat()).await;
    run(&database, "ALTER TABLE domains RENAME COLUMN domain TO gone").await;
    assert!(lead_moves(&state, &TeamId::first(), None, LedBy::Anything).await.is_err());
    assert_eq!(waiting(&state, 2).await, [0, 1]);
    run(&database, "ALTER TABLE domains RENAME COLUMN gone TO domain").await;

    says(&state, "srv_2", &previews).await;
    assert!(leads(&state).await);
    assert_eq!(waiting(&state, 2).await, [1]);
    for lacks in &production {
        let others: Vec<_> = production.iter().filter(|name| *name != lacks).cloned().collect();
        says(&state, "srv_2", &others).await;
        assert!(!leads(&state).await, "{lacks}");
    }
    says(&state, "srv_2", &production).await;
    assert!(leads(&state).await);
}
