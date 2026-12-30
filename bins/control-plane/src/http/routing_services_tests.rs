use std::collections::BTreeSet;

use weft_adapter_postgres::RoutingServices;
use weft_domain::marketplace::{NewWork, ServiceStatus, TemplateId, WORK_LASTS};
use weft_domain::{
    BackupId, Move, MoveCause, MoveId, MovePhase, Placement, ServerRecord, ServiceId, ServiceWorkId, Spread,
    SpreadPhase, TeamId,
};
use weft_testkit::marketplace_store::service;

use super::super::routing_table::table_of;
use super::*;
use crate::fixtures::project;

const NOW: Timestamp = Timestamp::from_millis(1_000);

fn id(server: &str) -> ServerId {
    ServerId::parse(server).unwrap()
}

fn placed(project: &str, environment: EnvTarget, server: &str) -> Placement {
    let project = ProjectId::parse(&format!("prj_{project}")).unwrap();
    Placement { project, environment, server: id(server), memory_mb: 256, placed_at: NOW }
}

fn link(project: &str, target: EnvTarget) -> MarketplaceLink {
    MarketplaceLink { project: ProjectId::parse(&format!("prj_{project}")).unwrap(), target }
}

/// `srv_<n>` at 203.0.113.`n`, whose agent has said its router's key.
fn server(n: u8) -> ServerRecord {
    let mut report = weft_domain::AgentReport::new("0.3.0", Some(2048));
    report.address = Some([203, 0, 113, n].into());
    report.router_key = Some(key(n));
    let team = TeamId::parse("team_a").unwrap();
    ServerRecord::new(id(&format!("srv_{n}")), team, &report, Timestamp::from_millis(0))
}

fn key(n: u8) -> String {
    format!("ed25519:{}", format!("{n:02x}").repeat(32))
}

/// `db` runs on srv_1, linked to `web` in both environments and to `api` in production alone. Production of `web` is on
/// srv_2 and its previews are on srv_3; both of `api`'s are on srv_4. srv_5 has `docs`, which is linked to nothing.
fn team() -> TeamReading {
    use EnvTarget::{Preview, Production};
    let db = MarketplaceService {
        server: Some(id("srv_1")),
        status: ServiceStatus::Running,
        links: [link("web", Production), link("web", Preview), link("api", Production)].into(),
        ..service("team_a", "db", "svc_db")
    };
    TeamReading {
        projects: ["web", "api", "docs"].map(project).into(),
        placements: vec![
            placed("web", Production, "srv_2"),
            placed("web", Preview, "srv_3"),
            placed("api", Production, "srv_4"),
            placed("api", Preview, "srv_5"),
            placed("docs", Production, "srv_5"),
        ],
        servers: (1..=6).map(server).collect(),
        services: RoutingServices { services: vec![db], ..Default::default() },
        ..Default::default()
    }
}

fn said_at(read: &TeamReading, server: &str, now: Timestamp) -> Option<RoutedServices> {
    table_of(read, Some(&id(server)), now).services
}

fn said(read: &TeamReading, server: &str) -> Option<RoutedServices> {
    said_at(read, server, NOW)
}

/// The servers whose table names a service.
fn told(read: &TeamReading) -> Vec<String> {
    let names = |server: &String| said(read, server).is_some_and(|said| !said.services.is_empty());
    (1..=6).map(|n| format!("srv_{n}")).filter(names).collect()
}

#[test]
fn a_service_is_named_where_it_runs_and_where_an_app_linked_to_it_does() {
    let read = team();
    assert_eq!(told(&read), ["srv_1", "srv_2", "srv_3", "srv_4"], "a preview of `api` is not linked");
    let there = said(&read, "srv_1").unwrap();
    let production = |project: &str| (project.to_owned(), RouteEnvironment::Production);
    let links: Vec<_> =
        there.services[0].links.iter().map(|link| (link.project.clone(), link.environment)).collect();
    let web_previews = ("prj_web".to_owned(), RouteEnvironment::Preview);
    assert_eq!(links, [production("prj_api"), production("prj_web"), web_previews]);
    let db = &there.services[0];
    assert_eq!((&*db.id, &*db.name, db.port, &*db.server), ("svc_db", "db", 5432, "srv_1"));
    let callers: Vec<_> =
        there.callers.iter().map(|of| (&*of.project, of.environment, of.servers.join(" "))).collect();
    assert_eq!(
        callers,
        [
            ("prj_api", RouteEnvironment::Production, "srv_4".to_owned()),
            ("prj_web", RouteEnvironment::Production, "srv_2".to_owned()),
            ("prj_web", RouteEnvironment::Preview, "srv_3".to_owned()),
        ]
    );
    assert!(said(&read, "srv_2").unwrap().to_run.is_none(), "it runs none itself");
    assert_eq!(table_of(&read, None, NOW).services, None, "a caller that does not say which server it is");
}

#[test]
fn a_spread_and_both_ends_of_a_move_are_told_as_the_app_s_home_is() {
    let team_a = TeamId::parse("team_a").unwrap();
    let web = link("web", EnvTarget::Production).project;
    let mut read = team();
    read.spreads = vec![Spread {
        team: team_a.clone(),
        project: web.clone(),
        server: id("srv_5"),
        memory_mb: 256,
        phase: SpreadPhase::Starting,
        made_at: NOW,
        left_at: None,
    }];
    assert_eq!(told(&read), ["srv_1", "srv_2", "srv_3", "srv_4", "srv_5"]);
    let mut read = team();
    read.moving = vec![Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: team_a,
        project: web,
        environment: EnvTarget::Production,
        from: id("srv_2"),
        to: id("srv_6"),
        memory_mb: 256,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: NOW,
        changed_at: NOW,
        names_at: None,
        led_at: None,
        why: None,
    }];
    assert_eq!(told(&read), ["srv_1", "srv_2", "srv_3", "srv_4", "srv_6"], "booked");
    assert_eq!(said(&read, "srv_1").unwrap().callers[1].servers, ["srv_2", "srv_6"]);
    read.placements[0].server = id("srv_6");
    assert_eq!(told(&read), ["srv_1", "srv_2", "srv_3", "srv_4", "srv_6"], "switched");
}

/// A router takes a service on a listed server for one that is not its own.
#[test]
fn the_other_servers_are_listed_with_their_keys_and_never_the_one_that_asks() {
    let mut read = team();
    read.servers[2].held.router_key = None;
    read.servers[2].router_key = None;
    let listed = |read: &TeamReading, server: &str| -> Vec<(String, String)> {
        let servers = said(read, server).unwrap().servers;
        servers.into_iter().map(|server| (server.id, server.router_key)).collect()
    };
    let known = |n: u8| (format!("srv_{n}"), key(n));
    assert_eq!(listed(&read, "srv_1"), [known(2), known(4)], "srv_3 has said no key");
    assert_eq!(listed(&read, "srv_2"), [known(1), known(4)]);
}

#[test]
fn a_stopped_project_and_one_taken_down_are_named_nowhere() {
    let mut read = team();
    read.projects[0].stopped = weft_testkit::stopped_project().stopped;
    // As `TeamReading::of` leaves out one that is taken down, whose links stay.
    read.projects.remove(1);
    assert_eq!(told(&read), ["srv_1"]);
    let there = said(&read, "srv_1").unwrap();
    assert_eq!((&there.services[0].links, &there.callers, &there.servers), (&vec![], &vec![], &vec![]));
}

#[test]
fn a_team_with_no_service_has_the_table_it_had() {
    let read = TeamReading { services: RoutingServices::default(), ..team() };
    for n in 1..=6 {
        let table = serde_json::to_string(&table_of(&read, Some(&id(&format!("srv_{n}"))), NOW)).unwrap();
        assert!(!table.contains("services"), "{table}");
    }
}

/// Which servers' tables are others after `change`.
fn changed(change: impl Fn(&mut TeamReading)) -> Vec<String> {
    let (before, mut after) = (team(), team());
    change(&mut after);
    let servers = (1..=6).map(|n| format!("srv_{n}"));
    servers.filter(|server| said(&before, server) != said(&after, server)).collect()
}

#[test]
fn a_link_an_unlink_and_a_delete_change_the_table_of_every_server_that_has_to_do_with_it() {
    let db = |read: &mut TeamReading, links: &dyn Fn(&mut BTreeSet<MarketplaceLink>)| {
        links(&mut read.services.services[0].links);
    };
    let docs = link("docs", EnvTarget::Production);
    let linked = changed(|read| db(read, &|links| assert!(links.insert(docs.clone()))));
    assert_eq!(linked, ["srv_1", "srv_2", "srv_3", "srv_4", "srv_5"]);
    let api = link("api", EnvTarget::Production);
    let unlinked = changed(|read| db(read, &|links| assert!(links.remove(&api))));
    assert_eq!(unlinked, ["srv_1", "srv_2", "srv_3", "srv_4"]);
    let deleted = |read: &mut TeamReading| {
        let gone = read.services.services.remove(0);
        read.services.gone.push((gone.id, id("srv_1")));
    };
    assert_eq!(changed(deleted), ["srv_1", "srv_2", "srv_3", "srv_4"]);
    let mut read = team();
    deleted(&mut read);
    let there = said(&read, "srv_1").unwrap();
    assert!(there.to_run.is_some() && there.services.is_empty(), "it has that one to remove: {there:?}");
    read.services.gone.clear();
    assert_eq!(said(&read, "srv_1"), None, "it said that nothing of it is left");
}

fn begins(service: &mut MarketplaceService) {
    let work = ServiceWorkId::parse("wrk_1").unwrap();
    service.begin(work, &NewWork::Restore(BackupId::parse("bak_1").unwrap()), NOW).unwrap();
}

/// A text that stays as it is keeps a server from asking again: it would never make a backup, or start a service.
#[test]
fn what_a_server_is_to_run_has_another_text_whenever_that_changes() {
    let mut read = team();
    let mut texts = BTreeSet::new();
    let mut is_new = |read: &TeamReading, now: Timestamp, what: &str| {
        let text = said_at(read, "srv_1", now).unwrap().to_run.unwrap();
        assert_eq!(said_at(read, "srv_1", now).unwrap().to_run.as_ref(), Some(&text), "{what}, read again");
        assert!(texts.insert(text), "{what}");
    };
    is_new(&read, NOW, "as it was");
    read.services.services[0].status = ServiceStatus::Stopped;
    is_new(&read, NOW, "stopped");
    read.services.services[0].status = ServiceStatus::Running;
    read.services.services[0].port = Some(20_001);
    begins(&mut read.services.services[0]);
    is_new(&read, NOW, "a restore begins");
    let of = read.services.services[0].id.clone();
    read.services.buckets = vec![(of.clone(), NOW, None)];
    is_new(&read, NOW, "with a bucket");
    read.services.buckets = vec![(of.clone(), NOW.plus(WORK_LASTS), None)];
    is_new(&read, NOW, "with another key for it");
    read.services.buckets = vec![(of, NOW.plus(WORK_LASTS), Some(NOW))];
    is_new(&read, NOW, "with the team's own bucket");
    is_new(&read, NOW.plus(WORK_LASTS), "past the end of the restore");
    read.services.services[0].image = Some("postgres:16@sha256:0f".to_owned());
    is_new(&read, NOW, "another image");
    read.services.services[0].memory_mb = Some(700);
    is_new(&read, NOW, "other memory");
    read.services.gone = vec![(ServiceId::parse("svc_old").unwrap(), id("srv_1"))];
    is_new(&read, NOW, "one to remove");
    "another".clone_into(&mut read.key);
    is_new(&read, NOW, "a password that did not open may open now");
    let another = MarketplaceService { server: Some(id("srv_1")), ..service("team_a", "cache", "svc_cache") };
    read.services.services.push(another);
    is_new(&read, NOW, "another service");
}

#[test]
fn how_a_service_stands_is_news_to_its_own_server_alone() {
    let failed = |read: &mut TeamReading| read.services.services[0].status = ServiceStatus::Failed;
    assert_eq!(changed(failed), ["srv_1"]);
    assert_eq!(changed(|read| begins(&mut read.services.services[0])), ["srv_1"]);
    let elsewhere = |read: &mut TeamReading| {
        let gone = ServiceId::parse("svc_old").unwrap();
        read.services.gone.push((gone, id("srv_6")));
    };
    assert_eq!(changed(elsewhere), ["srv_6"]);
}

#[test]
fn a_service_with_no_server_or_no_port_is_named_nowhere_and_still_run_where_it_is() {
    let unplaced = |read: &mut TeamReading| read.services.services[0].server = None;
    let mut read = team();
    unplaced(&mut read);
    assert_eq!(told(&read), Vec::<String>::new());
    let mut read = team();
    read.services.services[0].template = TemplateId::parse("no-longer-there").unwrap();
    assert_eq!(told(&read), Vec::<String>::new());
    assert!(said(&read, "srv_1").unwrap().to_run.is_some(), "its server is told that it cannot be started");
}
