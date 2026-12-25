//! The tabs of a project's page and the cards of the Servers page on a real Postgres: as many trips for thirty domains as
//! for one and while edge mode is turned off, and the same answers as from the stores in memory (decision 0265).

use std::sync::atomic::Ordering;

use axum::http::StatusCode;
use weft_adapter_postgres::PgStores;
use weft_domain::{
    CloudKind, CustomDomain, EdgeRecord, ProjectId, SaidTls, ServerApps, ServerId, ServerTls, TeamId,
    Timestamp,
};
use weft_ports::{AppStateStore, DomainStore, EdgeStore, EdgeWritten};

use super::super::project_list_teams_tests::plane;
use super::super::project_tabs_teams_tests::Tabbed;
use super::super::tests;
use super::relay::{Trip, new_database};
use super::teams::{self, PROJECT};
use super::{CALLS, IN_TROUBLE, MEASURED, count, count_at, verdict};
use crate::state::{AppState, Postgres};

const NOW: Timestamp = Timestamp::from_millis(1_000_000);

fn number(call: &str) -> usize {
    CALLS.into_iter().find(|(of, ..)| *of == call).unwrap().1
}

fn team() -> TeamId {
    TeamId::parse("team_octocat").unwrap()
}

/// `octocat`'s team and another, `PROJECT` of each with a domain: the database, its state, a cookie and `PROJECT`'s id.
async fn a_team(what: &str) -> (String, AppState<Postgres>, String, ProjectId) {
    let url = new_database(what).await;
    let state = teams::plane(&url).await;
    let jar = teams::two_teams(&state, 1).await;
    let project = state.projects().get(&team(), PROJECT).await.unwrap().id;
    (url, state, jar, project)
}

/// Gives `project` domains until it has `many`, and names them all.
async fn with_domains(stores: &PgStores, project: &ProjectId, many: usize) -> Vec<CustomDomain> {
    for i in DomainStore::list(stores, project).await.unwrap().len()..many {
        let domain = CustomDomain::parse(&format!("shop-{i}.example.com"), &[]).unwrap();
        stores.add(project, &domain).await.unwrap();
    }
    let domains = DomainStore::list(stores, project).await.unwrap();
    assert_eq!(domains.len(), many);
    domains
}

async fn on_an_edge(stores: &PgStores) -> EdgeRecord {
    let edge = EdgeRecord {
        team: team(),
        cloud: CloudKind::Hetzner,
        address_id: "1".to_owned(),
        address: "198.51.100.9".parse().unwrap(),
        region: None,
        holder: Some(ServerId::parse("srv_octocat_0").unwrap()),
        standby: None,
        routes: Default::default(),
        revision: 1,
        since: NOW,
        ending: None,
        names_left: None,
        read_at: None,
    };
    let EdgeWritten::Done(edge) = stores.start_edge(&edge).await.unwrap() else { panic!("no edge") };
    *edge
}

#[tokio::test]
async fn thirty_domains_are_listed_in_as_many_trips_as_one_with_an_edge_address_and_without() {
    let (url, state, jar, project) = a_team("tabs_domains").await;
    let mut wrong = String::new();
    for (many, edge) in [(1, false), (30, false), (30, true)] {
        with_domains(&state.custom_domains, &project, many).await;
        if edge {
            on_an_edge(&state.servers).await;
        }
        for call in ["domains.list", "uptime.get", "metrics.get", "env.list", "jobs.list"] {
            let (_, made) = count(&url, &jar, call).await;
            let what = format!("{call} of a project with {many} domains, on an edge address: {edge}");
            wrong.extend(verdict(&what, number(call), &made));
            let value = |trip: &Trip| matches!(trip, Trip::Ran(words) if words.contains("sealed"));
            assert!(call != "env.list" || !made.trips.iter().any(value), "it reads values: {made:?}");
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

#[tokio::test]
async fn a_certificate_in_trouble_costs_as_many_trips_for_thirty_domains_and_two_servers_as_for_one() {
    let (url, state, jar, project) = a_team("tabs_trouble").await;
    teams::spread(&state, PROJECT).await;
    let mut wrong = String::new();
    for (many, servers) in [(1, 1), (30, 1), (30, 2)] {
        let domains = with_domains(&state.custom_domains, &project, many).await;
        let refused = |domain: &CustomDomain| SaidTls {
            host: domain.to_string(),
            state: "refused".to_owned(),
            detail: Some("the authority found no answer".to_owned()),
            ..SaidTls::default()
        };
        for server in &["srv_octocat_0", "srv_octocat_100"][..servers] {
            let (server, tls) = (ServerId::parse(server).unwrap(), domains.iter().map(refused));
            let said = ServerApps { server, at: NOW, apps: Vec::new(), tls: ServerTls::held(tls) };
            state.app_states.record(&team(), said).await.unwrap();
        }
        let (_, made) = count(&url, &jar, "domains.list").await;
        let what = format!("domains.list with {many} in trouble, said by {servers}");
        wrong.extend(verdict(&what, IN_TROUBLE, &made));
    }
    assert!(wrong.is_empty(), "{wrong}");
}

#[tokio::test]
async fn the_metrics_of_one_deployment_are_read_in_as_many_trips_and_so_is_that_another_project_has_it() {
    let (url, state, jar, project) = a_team("tabs_one_deployment").await;
    teams::measured(&state).await;
    let ours = state.deployments().list(&project).await.unwrap().production.unwrap();
    let hubots = state.projects().get(&TeamId::parse("team_hubot").unwrap(), PROJECT).await.unwrap().id;
    let theirs = state.deployments().list(&hubots).await.unwrap().production.unwrap();
    let mut wrong = String::new();
    for (deployment, status) in [(ours, StatusCode::OK), (theirs, StatusCode::NOT_FOUND)] {
        let path = format!("/v1/projects/{PROJECT}/metrics?deployment={deployment}");
        let (_, made) = count_at(&url, &jar, &path, status).await;
        wrong.extend(verdict(&format!("metrics.get of one deployment, {status}"), MEASURED, &made));
    }
    assert!(wrong.is_empty(), "{wrong}");
}

#[tokio::test]
async fn the_cards_of_the_servers_page_are_read_in_as_many_trips_while_edge_mode_is_turned_off() {
    let (url, state, jar, _) = a_team("tabs_edge").await;
    let edge = on_an_edge(&state.servers).await;
    let mut wrong = String::new();
    for ending in [false, true] {
        if ending {
            let ended = state.servers.end_edge(&edge.team, edge.revision, NOW).await.unwrap();
            assert!(matches!(ended, EdgeWritten::Done(edge) if edge.ending.is_some()));
        }
        for call in ["clouds.list", "edge.show", "storage.show"] {
            let (_, made) = count(&url, &jar, call).await;
            wrong.extend(verdict(&format!("{call} with an edge, ending: {ending}"), number(call), &made));
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

#[tokio::test]
async fn postgres_shows_each_tab_as_the_stores_in_memory_do_to_two_teams_with_projects_of_the_same_names() {
    let alike = tests::state();
    let mut state = teams::plane(&new_database("tabs_two").await).await;
    state.domains = alike.domains.clone();
    state.freeze_previews_after = alike.freeze_previews_after;
    state.names_published.store(false, Ordering::Relaxed);
    let (kept, memory) = (plane(state), plane(alike));
    let (ours, expected) = (Tabbed::of(&kept, "octocat").await, Tabbed::of(&memory, "octocat").await);
    let alone = expected.told().await;
    assert_eq!(ours.told().await, alone, "alone");
    let (theirs, others) = (Tabbed::of(&kept, "hubot").await, Tabbed::of(&memory, "hubot").await);
    assert_eq!(ours.told().await, alone, "beside another team");
    assert_eq!(theirs.told().await, others.told().await);
}
