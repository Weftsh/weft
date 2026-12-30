//! `specs/tla/CallerPorts.tla`, of the port one revision reaches one service on.

use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::time::Duration;

use weft_contracts::{CALLERS_FILE, CALLERS_HELD_FILE, CallerPorts, ServiceLink};
use weft_testkit::TempDir;

use super::*;

const PRODUCTION: RouteEnvironment = RouteEnvironment::Production;
const APP: App<'_> = App { project: "prj_1", revision: "rev_1", environment: PRODUCTION };

fn service(id: &str, port: u16) -> RoutedService {
    RoutedService {
        id: format!("svc_{id}"),
        name: id.to_owned(),
        port,
        server: "srv_1".to_owned(),
        links: vec![ServiceLink { project: "prj_1".to_owned(), environment: PRODUCTION }],
        address: None,
    }
}

/// An agent whose router says only what a test writes for it with `router_holds`.
fn callers(data: &TempDir) -> Callers {
    let mut callers = Callers::load(data.path()).unwrap();
    callers.with_router(Duration::from_millis(100), || {});
    callers
}

fn listed(data: &Path) -> Vec<ServiceCallerPort> {
    let listed: CallerPorts = super::super::read(&data.join(CALLERS_FILE)).unwrap_or_default();
    listed.services
}

fn router_holds(data: &Path, services: Vec<ServiceCallerPort>) {
    let held = CallerPorts { ports: Vec::new(), services };
    std::fs::write(data.join(CALLERS_HELD_FILE), serde_json::to_vec(&held).unwrap()).unwrap();
}

/// `CallerPortsMC.must-fail-eager.cfg`.
#[test]
fn a_port_is_given_only_once_the_router_listens_on_it_for_exactly_that_revision_and_service() {
    let data = TempDir::new("agent-service-ports");
    let callers = callers(&data);
    let (db, cache) = (service("db", 5432), service("cache", 6379));
    let linked = [&db, &cache];
    let give = || callers.give_services(APP, &linked, &BTreeSet::new());
    let asked = || callers.services(APP, &linked, give, || false, 0).unwrap();
    give().unwrap();
    let given = listed(data.path());
    assert_eq!(given.len(), 2, "one for each service: {given:?}");
    let was = given.first().unwrap().clone();
    for other in [
        ServiceCallerPort { revision: "rev_old".to_owned(), ..was.clone() },
        ServiceCallerPort { service: "svc_old".to_owned(), ..was.clone() },
        ServiceCallerPort { project: "prj_old".to_owned(), ..was.clone() },
        ServiceCallerPort { environment: RouteEnvironment::Preview, ..was.clone() },
    ] {
        router_holds(data.path(), vec![other]);
        assert_eq!(asked(), (Vec::new(), vec!["db".to_owned(), "cache".to_owned()]));
    }
    router_holds(data.path(), vec![was.clone()]);
    let db_alone = ServicePort { inside: 5432, on_server: was.port };
    assert_eq!(asked(), (vec![db_alone], vec!["cache".to_owned()]), "the other still starts without");
    router_holds(data.path(), given);
    assert_eq!(asked().0.len(), 2);
}

/// `CallerPortsMC.must-fail-early.cfg` and `must-fail-command-alone.cfg`: what a running process sends to its port would be the next one's.
#[test]
fn a_port_something_else_has_is_given_up_for_another_only_while_nothing_else_of_the_revision_runs() {
    let data = TempDir::new("agent-service-ports-taken");
    let callers = callers(&data);
    let db = service("db", 5432);
    let give = || callers.give_services(APP, &[&db], &BTreeSet::new());
    let (first, other) = std::iter::repeat_with(|| {
        callers.keep_services(|_| None).unwrap();
        give().unwrap();
        let port = listed(data.path()).first().unwrap().port;
        (port, TcpListener::bind((Ipv4Addr::LOCALHOST, port)))
    })
    .take(5)
    .find_map(|(port, taken)| Some((port, taken.ok()?)))
    .expect("another test takes each port first");
    callers.services(APP, &[&db], give, || true, 0).unwrap();
    assert_eq!(listed(data.path()).first().unwrap().port, first, "a process of it sends there");
    let (command, another) = (callers.count_command("rev_1"), callers.count_command("rev_1"));
    for own in [0, 1] {
        callers.services(APP, &[&db], give, || false, own).unwrap();
        assert_eq!(listed(data.path()).first().unwrap().port, first, "a command of it does, asked by {own}");
    }
    drop(another);
    callers.services(APP, &[&db], give, || false, 0).unwrap();
    assert_eq!(listed(data.path()).first().unwrap().port, first, "the one command does, asked by the app");
    callers.services(APP, &[&db], give, || false, 1).unwrap();
    assert_ne!(listed(data.path()).first().unwrap().port, first, "asked by it alone");
    drop((command, other));
}

#[test]
fn a_port_taken_back_is_given_again_only_once_the_router_lets_go_of_it() {
    let data = TempDir::new("agent-service-ports-back");
    let callers = callers(&data);
    let db = service("db", 5432);
    callers.give_services(APP, &[&db], &BTreeSet::new()).unwrap();
    router_holds(data.path(), listed(data.path()));
    let held: Vec<u16> = listed(data.path()).iter().map(|given| given.port).collect();
    callers.keep_services(|_| None).unwrap();
    assert!(listed(data.path()).is_empty() && callers.ports().is_empty());
    let all: BTreeSet<u16> = (weft_domain::APP_PORTS.0..=weft_domain::APP_PORTS.1).collect();
    let but_held = all.into_iter().filter(|port| !held.contains(port)).collect();
    assert!(callers.give_services(APP, &[&db], &but_held).is_err(), "for a service");
    assert!(callers.give("rev_2", &but_held).is_err(), "for a revision's calls");
}

#[test]
fn the_agent_after_it_keeps_the_ports_it_gave() {
    let data = TempDir::new("agent-service-ports-kept");
    let db = service("db", 5432);
    callers(&data).give_services(APP, &[&db], &BTreeSet::new()).unwrap();
    let given = listed(data.path());
    let next = callers(&data);
    next.give_services(APP, &[&db], &BTreeSet::new()).unwrap();
    next.give("rev_1", &BTreeSet::new()).unwrap();
    assert_eq!(listed(data.path()), given);
    assert_eq!(next.ports().len(), 2);
}

/// One made as a preview's may have been promoted (decision 0248): the router judges it as what it is now.
#[test]
fn a_port_is_listed_for_the_environment_its_revision_runs_in_now() {
    let data = TempDir::new("agent-service-ports-promoted");
    let callers = callers(&data);
    let db = service("db", 5432);
    callers
        .give_services(App { environment: RouteEnvironment::Preview, ..APP }, &[&db], &BTreeSet::new())
        .unwrap();
    let port = listed(data.path()).first().unwrap().port;
    callers.keep_services(|_| Some(PRODUCTION)).unwrap();
    let now = listed(data.path());
    assert_eq!(
        now.iter().map(|given| (given.port, given.environment)).collect::<Vec<_>>(),
        [(port, PRODUCTION)]
    );
}
